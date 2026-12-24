// Voiceo cleanup worker. Runs as a child process of the Rust app.
//
// Protocol: one JSON request per stdin line, one JSON reply per stdout line.
//   request: { id, model, system, prompt, resume? }
//   reply:   { id, ok, text?, session?, error? }
//
// Authentication is the Claude Code login on this computer (~/.claude), never an API key:
// ANTHROPIC_API_KEY is removed from the environment so the SDK uses the subscription login.
// On Windows Claude Code needs Git for Windows' bash; its path is found here if not set.
//
// Every request is a plain text-only Claude call: no tools, no skills, no CLAUDE.md or settings
// files (settingSources: []), a single turn. `resume` continues an earlier dictation chat so the
// model keeps the prompt and style without re-sending the history; the Rust side decides when
// to start a fresh chat.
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

async function run(req) {
  let text = "";
  let session = null;
  let error = null;
  for await (const msg of query({
    prompt: req.prompt,
    options: {
      model: req.model,
      systemPrompt: req.system,
      tools: [],
      allowedTools: [],
      settingSources: [],
      maxTurns: 1,
      persistSession: true,
      resume: req.resume || undefined,
      env: sdkEnv(process.env),
    },
  })) {
    if (msg.session_id) session = msg.session_id;
    if (msg.type === "result") {
      if (msg.subtype === "success") text = (msg.result || "").trim();
      else error = (msg.errors && msg.errors.join("; ")) || msg.subtype || "unbekannter Fehler";
    }
  }
  if (error) return { ok: false, error, session };
  return { ok: text !== "", text, session };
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
      out({ id: req.id, ...(await run(req)) });
    } catch (e) {
      out({ id: req.id, ok: false, error: String(e && e.message ? e.message : e) });
    }
  });
});
// stdin closed (app exited or sidecar restarted): finish queued requests, then leave
rl.on("close", () => chain.then(() => process.exit(0)));
