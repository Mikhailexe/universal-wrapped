/** Preferences the person chose, kept in the database beside the tracked data.
 *
 *  They are read once, before the first paint, so the app opens the way it was left: same
 *  substrate, same page, same month, same period. Every change is written straight back, so
 *  closing the window and reopening it changes nothing. The store is the same one the CLI reads,
 *  which means the desktop app and the terminal agree about what he was looking at. */

let cache: Record<string, string> = {};

export async function loadSettings(): Promise<void> {
  try {
    const r = await fetch("/api/settings");
    const d = await r.json();
    cache = (d?.settings as Record<string, string>) ?? {};
  } catch {
    cache = {}; /* an older server: every page falls back to its default */
  }
}

export const getSetting = (key: string, fallback: string): string => cache[key] ?? fallback;

export function setSetting(key: string, value: string): void {
  if (cache[key] === value) return;
  cache[key] = value;
  fetch("/api/settings", {
    method: "POST",
    headers: { "X-Wrapped": "1", "Content-Type": "application/json" },
    body: JSON.stringify({ key, value }),
  }).catch(() => { /* the choice holds for this session even if the write fails */ });
}
