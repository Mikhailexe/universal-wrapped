// Reports the website in front to the local Universal Wrapped app.
//
// The app binds an ephemeral port, so the extension finds it by asking /api/info on a small range of
// ports for the app's marker. Nothing leaves 127.0.0.1: there is no other network call in this file.
// The app records one minute per report, so a report once a minute is the resolution it uses.

const PORTS = Array.from({ length: 14 }, (_, i) => 8787 + i); // 8787..8800
// Exactly the range the app binds in (EXT_PORT_FIRST..EXT_PORT_LAST in dashboard.rs): it takes
// the first free port there, and only when all 14 are busy does it sit outside the range, which is
// when the number has to be typed on the options page.
const MARKER = "universal-wrapped";
const API = "/api/ext/visit";

let knownPort = null;

async function probe(force) {
  const saved = await chrome.storage.local.get(["port", "manualPort"]);
  if (saved.manualPort) {
    knownPort = Number(saved.manualPort);
    return knownPort;
  }
  if (knownPort && !force) return knownPort;
  for (const p of PORTS) {
    try {
      const r = await fetch(`http://127.0.0.1:${p}/api/info`, { cache: "no-store" });
      if (!r.ok) continue;
      const j = await r.json();
      if (j && j.app === MARKER) {
        knownPort = p;
        await chrome.storage.local.set({ port: p, error: "" });
        return p;
      }
    } catch (e) {
      /* nothing listening on that port */
    }
  }
  knownPort = null;
  await chrome.storage.local.set({
    port: null,
    error:
      "No Universal Wrapped app answered on 127.0.0.1:8787-8800. Start the desktop app (or `wrapped dashboard`). If the app shows a different port, type it on this page.",
  });
  return null;
}

async function post(port, payload) {
  return fetch(`http://127.0.0.1:${port}${API}`, {
    method: "POST",
    headers: { "X-Wrapped": "1", "Content-Type": "application/json" },
    body: JSON.stringify(payload),
    cache: "no-store",
  });
}

async function report() {
  const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  if (!tab || !tab.url || !/^https?:/i.test(tab.url)) return; // internal pages, new tab, files
  const payload = { url: tab.url, title: tab.title || "", ts: Math.floor(Date.now() / 1000) };
  let port = await probe(false);
  if (!port) return;
  let ok = false;
  try {
    const r = await post(port, payload);
    ok = r.ok;
  } catch (e) {
    ok = false;
  }
  if (!ok) {
    // The app may have restarted on another port.
    port = await probe(true);
    if (!port) return;
    try {
      ok = (await post(port, payload)).ok;
    } catch (e) {
      ok = false;
    }
  }
  const host = (() => {
    try {
      return new URL(tab.url).hostname.replace(/^www\./, "");
    } catch (e) {
      return "";
    }
  })();
  await chrome.storage.local.set({
    lastOk: Date.now(),
    lastHost: host,
    lastError: ok ? "" : "The app did not accept the report.",
  });
}

chrome.alarms.create("tick", { periodInMinutes: 1 });
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name === "tick") report();
});
chrome.runtime.onInstalled.addListener(() => report());
chrome.runtime.onStartup.addListener(() => report());
chrome.tabs.onActivated.addListener(() => report());
chrome.tabs.onUpdated.addListener((id, info) => {
  if (info.url || info.status === "complete") report();
});
chrome.windows.onFocusChanged.addListener(() => report());
chrome.runtime.onMessage.addListener((msg, sender, respond) => {
  if (msg && msg.type === "test") {
    report().then(async () => respond(await chrome.storage.local.get(["port", "lastHost", "lastOk", "error", "lastError"])));
    return true; // keep the channel open for the async answer
  }
});
