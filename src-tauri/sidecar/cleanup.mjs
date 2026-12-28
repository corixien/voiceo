// Voiceo cleanup worker. Runs as a child process of the Rust app.
//
// Protocol: one JSON request per stdin line, one JSON reply per stdout line.
//   request: { id, model, system, prompt, newChat }
//   reply:   { id, ok, text?, error? }
//
// The worker keeps ONE Claude Code session open (streaming input). Each dictation is one more user
// message in that session, so the CLI process is not started again per dictation (starting it cost
// 20 to 25 s per request). `newChat: true` closes the session and opens a fresh one; a changed system
// prompt or model does the same.
//
// Authentication is the Claude Code login on this computer (~/.claude), never an API key:
// ANTHROPIC_API_KEY is removed from the environment so the SDK uses the subscription login.
// On Windows Claude Code needs Git for Windows' bash; its path is found here if not set.
import { query } from "@anthropic-ai/claude-agent-sdk";
import readline from "node:readline";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { env as processEnv } from "node:process";

const BASH_CANDIDATES = [
  "C:\\Program Files\\Git\\bin\\bash.exe",
  join(processEnv.USERPROFILE || "", "scoop", "apps", "git", "current", "bin", "bash.exe"),
  "C:\\Program Files (x86)\\Git\\bin\\bash.exe",
];

export function sdkEnv(env) {
  const copy = { ...env };
  delete copy.ANTHROPIC_API_KEY;
  delete copy.ANTHROPIC_AUTH_TOKEN;
  if (!copy.CLAUDE_CODE_GIT_BASH_PATH) {
    const bash = BASH_CANDIDATES.find((p) => p && existsSync(p));
    if (bash) copy.CLAUDE_CODE_GIT_BASH_PATH = bash;
  }
  return copy;
}

const out = (obj) => process.stdout.write(JSON.stringify(obj) + "\n");

/** An open Claude Code session: dictations go in through `queue`, answers come out of `iter`. */
class Session {
  constructor(model, system) {
    this.model = model;
    this.system = system;
    this.queue = [];
    this.wake = null;
    this.closed = false;
    const self = this;
    const input = (async function* () {
      while (!self.closed) {
        if (self.queue.length) {
          yield self.queue.shift();
        } else {
          await new Promise((resolve) => (self.wake = resolve));
          self.wake = null;
        }
      }
    })();
    this.iter = query({
      prompt: input,
      options: {
        model,
        systemPrompt: system,
        tools: [],
        allowedTools: [],
        settingSources: [],
        persistSession: false,
        env: sdkEnv(processEnv),
      },
    })[Symbol.asyncIterator]();
  }

  /** Sends one dictation and returns the model's answer (its `result` message). */
  async ask(prompt) {
    this.queue.push({
      type: "user",
      message: { role: "user", content: prompt },
      parent_tool_use_id: null,
      session_id: "",
    });
    if (this.wake) this.wake();
    let apiError = null;
    for (;;) {
      const { value: msg, done } = await this.iter.next();
      if (done) throw new Error("Claude-Sitzung beendet");
      // an API failure (expired login, rate limit...) arrives as an assistant message with `error`, and
      // its text comes back in a `success` result with is_error set: never hand that text out as an answer
      if (msg.type === "assistant" && msg.error) apiError = msg.error;
      if (msg.type === "result") {
        if (msg.is_error || apiError) {
          const why = apiError || msg.subtype || "unknown";
          throw new Error(`${why}: ${(msg.result || (msg.errors && msg.errors.join("; ")) || "").trim()}`);
        }
        if (msg.subtype === "success") return (msg.result || "").trim();
        throw new Error((msg.errors && msg.errors.join("; ")) || msg.subtype || "unbekannter Fehler");
      }
    }
  }

  close() {
    this.closed = true;
    if (this.wake) this.wake();
    try { this.iter.return?.(); } catch (_) {}
  }
}

let session = null;

async function handle(req) {
  const fresh = req.newChat || !session || session.model !== req.model || session.system !== req.system;
  if (fresh) {
    if (session) session.close();
    session = new Session(req.model, req.system);
  }
  try {
    const text = await session.ask(req.prompt);
    return text === "" ? { ok: false, error: "leere Antwort" } : { ok: true, text };
  } catch (e) {
    // the session is unusable after an error: the next request starts a new one
    session.close();
    session = null;
    return { ok: false, error: String((e && e.message) || e) };
  }
}

const rl = readline.createInterface({ input: process.stdin });
// requests are handled one after another (the Rust side waits for each reply)
let chain = Promise.resolve();
rl.on("line", (line) => {
  chain = chain.then(async () => {
    let req;
    try {
      req = JSON.parse(line);
    } catch {
      return;
    }
    try {
      out({ id: req.id, ...(await handle(req)) });
    } catch (e) {
      out({ id: req.id, ok: false, error: String((e && e.message) || e) });
    }
  });
});
// stdin closed (app exited or worker restarted): finish queued requests, then leave
rl.on("close", () => chain.then(() => { session?.close(); process.exit(0); }));
