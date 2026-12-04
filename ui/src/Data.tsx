import { useEffect, useRef, useState } from "react";

type Msg = { ok: boolean; text: string } | null;
type Info = Record<string, number | string> | null;

async function post(url: string, body: BodyInit, ctype?: string): Promise<{ ok: boolean; text: string }> {
  try {
    const headers: Record<string, string> = { "X-Wrapped": "1" };
    if (ctype) headers["Content-Type"] = ctype;
    const r = await fetch(url, { method: "POST", headers, body });
    const j = await r.json();
    return j.ok ? { ok: true, text: j.message } : { ok: false, text: j.error || "Failed" };
  } catch (e) {
    return { ok: false, text: `Failed: ${(e as Error).message}` };
  }
}

function FileCard({ title, hint, accept, kind, onDone }: { title: string; hint: string; accept: string; kind: string; onDone: () => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<Msg>(null);
  const pick = async (f: File | undefined) => {
    if (!f) return;
    setBusy(true);
    setMsg(null);
    const r = await post(`/api/import?kind=${kind}&name=${encodeURIComponent(f.name)}`, f);
    setMsg(r);
    setBusy(false);
    if (ref.current) ref.current.value = "";
    if (r.ok) onDone();
  };
  return (
    <section className="glass d-card">
      <h2>{title}</h2>
      <p>{hint}</p>
      <input ref={ref} type="file" accept={accept} hidden onChange={(e) => pick(e.target.files?.[0])} />
      <button className="d-btn" disabled={busy} onClick={() => ref.current?.click()}>{busy ? "Importing… (big files take a minute)" : "Choose file"}</button>
      {msg && <div className={msg.ok ? "d-ok" : "d-err"}>{msg.text}</div>}
    </section>
  );
}

export default function DataView({ onBack }: { onBack: () => void }) {
  const [info, setInfo] = useState<Info>(null);
  const [user, setUser] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<Msg>(null);
  const refresh = () => {
    fetch("/api/recap?scope=year").then((r) => r.json()).then((d) => setInfo(d.db ?? null)).catch(() => setInfo(null));
  };
  useEffect(refresh, []);
  const sync = async () => {
    setBusy(true);
    setMsg(null);
    const r = await post("/api/github", JSON.stringify({ user, token }), "application/json");
    setMsg(r);
    setBusy(false);
    setToken("");
    if (r.ok) refresh();
  };
  return (
    <div className="d-wrap">
      <header className="glass s-head">
        <h1>Data</h1>
        <div className="s-nav"><button onClick={onBack}>← Back to Stats</button></div>
      </header>
      <div className="d-grid">
        <FileCard title="Spotify export" kind="spotify" accept=".zip,.json" onDone={refresh}
          hint="Your 'Extended streaming history' download from Spotify (my_spotify_data.zip). Pick the ZIP as it is." />
        <FileCard title="YouTube watch history" kind="youtube" accept=".zip,.json,.html" onDone={refresh}
          hint="Google Takeout > YouTube > watch-history (.json or .html), or the whole Takeout ZIP." />
        <section className="glass d-card">
          <h2>GitHub</h2>
          <p>Username is enough for public activity. A token adds private repos; it is used for this sync only and is not saved.</p>
          <input className="d-in" placeholder="GitHub username" value={user} onChange={(e) => setUser(e.target.value)} />
          <input className="d-in" type="password" placeholder="Token (optional, not saved)" value={token} onChange={(e) => setToken(e.target.value)} />
          <button className="d-btn" disabled={busy || !user.trim()} onClick={sync}>{busy ? "Syncing…" : "Sync GitHub"}</button>
          {msg && <div className={msg.ok ? "d-ok" : "d-err"}>{msg.text}</div>}
        </section>
        <FileCard title="Add an old wrapped.db" kind="db" accept=".db,.sqlite" onDone={refresh}
          hint="Merge data from a wrapped.db you made earlier. Existing data is kept, duplicates are skipped." />
      </div>
      <section className="glass d-card d-info">
        <h2>Where your data lives</h2>
        {info ? <p><code>{String(info.path)}</code><br />{Object.entries(info).filter(([k, v]) => typeof v === "number" && k !== "last_sample_ts").map(([k, v]) => `${(v as number).toLocaleString()} ${k.replace(/_/g, " ")}`).join(" · ")}<br />Everything stays on this PC.</p> : <p>Loading…</p>}
      </section>
    </div>
  );
}
