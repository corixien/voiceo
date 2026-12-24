// Runs the shared settings UI (src/index.html + app.js) inside the Android WebView:
// maps the Tauri API the UI expects to the Kotlin bridge and adds Android-only bits.
(() => {
  document.documentElement.classList.add("android");
  const pending = new Map();
  const listeners = {};
  let nextId = 1;
  window.__voiceoResolve = (id, ok, json) => {
    const p = pending.get(id);
    if (!p) return;
    pending.delete(id);
    const v = JSON.parse(json);
    ok ? p.res(v) : p.rej(v);
  };
  window.__voiceoEmit = (name, payload) => (listeners[name] || []).forEach((cb) => cb({ payload }));
  window.__TAURI__ = {
    core: {
      invoke(cmd, args = {}) {
        return new Promise((res, rej) => {
          const id = nextId++;
          pending.set(id, { res, rej });
          VoiceoBridge.invoke(id, cmd, JSON.stringify(args));
        });
      },
    },
    event: {
      listen(name, cb) {
        (listeners[name] = listeners[name] || []).push(cb);
        return Promise.resolve(() => {});
      },
    },
  };

  // navigator.clipboard is unavailable on file: pages
  try { Object.defineProperty(navigator, "clipboard", { value: { writeText: (t) => { VoiceoBridge.copy(t); return Promise.resolve(); } } }); } catch (_) {}

  // window / status bar follow the UI theme
  new MutationObserver(() => VoiceoBridge.theme(document.documentElement.dataset.theme || "dark"))
    .observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

  const de = () => window.LANG !== "en";
  window.platformChecks = async (s) => {
    const row = (ok, name, okText, badText) => [ok, name, ok ? okText : badText];
    const checks = [
      row(s.api_key || s.deepgram_key, de() ? "Speech-to-Text-Key" : "Speech-to-text key", de() ? "Gesetzt" : "Set", de() ? "Fehlt" : "Missing"),
      row(s.accessibility, de() ? "Bedienungshilfe" : "Accessibility service", de() ? "Aktiv: Overlay, Einfügen, Lernen" : "On: overlay, insert, learn",
        s.restricted ? (de() ? "Von Android gesperrt (App nicht aus einem Store): per adb freigeben, siehe README" : "Blocked by Android (app not from a store): allow it via adb, see README")
                     : (de() ? "Aus. Nötig für Overlay, Einfügen und Lernen" : "Off. Needed for overlay, insert and learning")),
      row(s.mic, de() ? "Mikrofon" : "Microphone", de() ? "Erlaubt" : "Allowed", de() ? "Nicht erlaubt" : "Not allowed"),
      row(s.notifications, de() ? "Benachrichtigung" : "Notification", de() ? "Erlaubt" : "Allowed", de() ? "Aus. Nötig für die Aufnahme-Anzeige" : "Off. Needed for the recording notice"),
    ];
    return { checks, needSetup: !(s.accessibility && s.mic && s.notifications), core: s.accessibility && s.mic && !!(s.api_key || s.deepgram_key) };
  };

  window.addEventListener("DOMContentLoaded", () => {
    if (window.I18N) { I18N.de["general.sub"] = "Groq-Key, Sprache, Overlay."; I18N.en["general.sub"] = "Groq key, language, overlay."; }
  });

  // bottom bar: sliding pill indicator (same spring as the desktop sidebar), horizontal
  window.addEventListener("DOMContentLoaded", () => {
    window.moveIndicator = () => {
      const b = document.querySelector("#nav button.active"), ind = document.querySelector("#nav-ind");
      if (!b || !ind) return;
      ind.style.width = b.offsetWidth + "px"; ind.style.height = b.offsetHeight + "px";
      ind.style.transform = `translateX(${b.offsetLeft}px)`;
    };
    window.moveIndicator();
    addEventListener("resize", window.moveIndicator);
  });

  // keyboard button settings (Android only)
  window.addEventListener("DOMContentLoaded", () => {
    const sec = document.querySelector("#tab-general");
    if (!sec) return;
    const card = document.createElement("div");
    card.className = "card";
    card.id = "kb-card";
    card.innerHTML = `<h2 id="kb-h"></h2>
      <div class="row"><div class="l"><b id="kb-on-t"></b><small id="kb-on-s"></small></div><label class="switch"><input type="checkbox" data-k="kb_button"><i></i></label></div>
      <div class="row"><div class="l"><b id="kb-size-t"></b><small id="kb-size-s"></small></div><input type="number" data-k="kb_button_size" min="28" max="120" step="2"></div>
      <div class="row"><div class="l"><b id="kb-lock-t"></b><small id="kb-lock-s"></small></div><label class="switch"><input type="checkbox" data-k="kb_button_locked"><i></i></label></div>
      <div class="row"><div class="l"><b id="kb-reset-t"></b></div><button class="btn" id="kb-reset"></button></div>`;
    sec.querySelector(".card").after(card);
    const assistant = document.createElement("div");
    assistant.className = "card";
    assistant.id = "assistant-card";
    assistant.innerHTML = `<h2 id="as-h"></h2>
      <div class="row"><div class="l"><b id="as-t"></b><small id="as-s"></small></div><button class="btn primary" id="as-open"></button></div>
      <div class="row"><div class="l"><small id="as-credit"></small></div></div>`;
    sec.querySelector(".card").before(assistant);
    assistant.querySelector("#as-open").onclick = () => { __TAURI__.core.invoke("open_assistant"); };
    const fill = () => {
      const T = (id, v) => { card.querySelector("#" + id).textContent = v; };
      const A = (id, v) => { assistant.querySelector("#" + id).textContent = v; };
      A("as-h", de() ? "Assistent" : "Assistant");
      A("as-t", de() ? "Claude Code, Codex und mehr auf dem Handy" : "Claude Code, Codex and more on the phone");
      A("as-s", de() ? "Chats, Handysteuerung, Routinen. Braucht einmalig die Einrichtung im Assistenten." : "Chats, phone control, routines. Needs a one-time setup in the assistant.");
      A("as-open", de() ? "Öffnen" : "Open");
      A("as-credit", de() ? "Der Assistent basiert auf Buddy von ghorbelhamdi (Apache-2.0)." : "The assistant is based on Buddy by ghorbelhamdi (Apache-2.0).");
      T("kb-h", de() ? "Tastatur-Button" : "Keyboard button");
      T("kb-on-t", de() ? "Button über der Tastatur" : "Button above the keyboard");
      T("kb-on-s", de() ? "Erscheint mit der Tastatur. Tippen startet das Diktat, nochmal tippen beendet es." : "Appears with the keyboard. Tap to start dictation, tap again to stop.");
      T("kb-size-t", de() ? "Größe (dp)" : "Size (dp)");
      T("kb-size-s", de() ? "Eine Taste ist etwa 40 bis 48 breit." : "A key is about 40 to 48 wide.");
      T("kb-lock-t", de() ? "Position sperren" : "Lock position");
      T("kb-lock-s", de() ? "Aus: Button mit dem Finger verschieben (gestrichelter Rand). Zum Einrichten ein Textfeld antippen, zum Beispiel das API-Key-Feld." : "Off: drag the button with your finger (dashed border). To set it up tap a text field, for example the API key field.");
      T("kb-reset-t", de() ? "Position zurücksetzen" : "Reset position");
      T("kb-reset", de() ? "Zurücksetzen" : "Reset");
    };
    fill();
    card.querySelector("#kb-reset").onclick = () => { __TAURI__.core.invoke("reset_kb_button"); };
    new MutationObserver(fill).observe(document.documentElement, { attributes: true, attributeFilter: ["lang"] });
  });

})();
