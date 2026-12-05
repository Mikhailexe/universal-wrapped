import { useEffect, useRef, useState } from "react";
import { SiteIcon } from "./SiteIcon";

type Msg = { ok: boolean; text: string } | null;
type Info = Record<string, number | string> | null;
type GhLive = { mode: string; refresh_minutes: number; last_ok_s_ago: number | null; error: string; busy: boolean; token_stored?: boolean };

function ago(s: number): string {
  if (s < 60) return `${s} s ago`;
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  return `${Math.round(s / 3600)} h ago`;
}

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

type Site = { host: string; name: string; color: string; today_minutes: number; week_minutes: number; last_seen_s_ago: number | null; has_icon?: boolean; icon_at?: string | null };
type SiteData = { sites: Site[]; seen: { host: string; week_minutes: number }[]; extension_reports: number };

function SitesCard() {
  const [d, setD] = useState<SiteData | null>(null);
  const retriedIcon = useRef(false);
  const load = () =>
    fetch("/api/sites")
      .then((r) => r.json())
      .then((j: SiteData) => {
        setD(j);
        // A newly added site fetches its icon in the background; look once more shortly after.
        if (!retriedIcon.current && (j.sites ?? []).some((s) => !s.has_icon)) {
          retriedIcon.current = true;
          setTimeout(load, 4000);
        }
      })
      .catch(() => setD(null));
  useEffect(() => {
    load();
    const t = setInterval(load, 20000);
    return () => clearInterval(t);
  }, []);
  const save = async (s: Site, patch: { name?: string; color?: string }) => {
    await post("/api/sites", JSON.stringify({ host: s.host, name: patch.name ?? s.name, color: patch.color ?? s.color }), "application/json");
    load();
  };
  const track = async (host: string) => {
    const first = host.split(".")[0];
    await post("/api/sites", JSON.stringify({ host, name: first.charAt(0).toUpperCase() + first.slice(1), color: "#8957e5" }), "application/json");
    load();
  };
  const drop = async (host: string) => {
    await post("/api/sites/remove", JSON.stringify({ host }), "application/json");
    load();
  };
  const sites = d?.sites ?? [];
  const seen = d?.seen ?? [];
  return (
    <section className="glass d-card d-wide">
      <h2>Websites</h2>
      <p>
        The browser extension reports the site you have in front, so it can be counted like an app. It sends the address and the
        title to this app only; page contents are never read.
      </p>
      {d && d.extension_reports === 0 && (
        <p className="d-note">
          Nothing reported yet. Install the extension from the <code>extension</code> folder in the project: open your browser's
          extensions page, turn on Developer mode, Load unpacked, pick that folder. Its README covers Chromium browsers.
        </p>
      )}
      {sites.map((s) => (
        <div className="site-row" key={s.host}>
          <SiteIcon host={s.host} name={s.name} color={s.color} hasIcon={s.has_icon} />
          <div className="site-main">
            <input
              className="site-name"
              defaultValue={s.name}
              onBlur={(e) => {
                const v = e.target.value.trim();
                if (v && v !== s.name) save(s, { name: v });
              }}
            />
            <span className="site-host">{s.host} · {s.today_minutes} min today · {s.week_minutes} min in 7 days</span>
          </div>
          <input className="site-color" type="color" defaultValue={s.color} onChange={(e) => save(s, { color: e.target.value })} />
          <button className="site-x" onClick={() => drop(s.host)} title="Stop tracking this site">Remove</button>
        </div>
      ))}
      {seen.length > 0 && (
        <>
          <p className="d-note">Seen but not tracked. Add one to give it a name and a colour of its own.</p>
          {seen.map((h) => (
            <div className="site-row" key={h.host}>
              <span className="site-icon site-icon-ghost">+</span>
              <div className="site-main">
                <span className="site-name-txt">{h.host}</span>
                <span className="site-host">{h.week_minutes} min in 7 days</span>
              </div>
              <button className="d-btn d-btn-sm" onClick={() => track(h.host)}>Track</button>
            </div>
          ))}
        </>
      )}
    </section>
  );
}

export default function DataView({ onBack }: { onBack: () => void }) {
  const [info, setInfo] = useState<Info>(null);
  const [gh, setGh] = useState<GhLive | null>(null);
  const [user, setUser] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<Msg>(null);
  const [scope, setScope] = useState("all");
  const [confirm, setConfirm] = useState("");
  const [importsToo, setImportsToo] = useState(true);
  const [delMsg, setDelMsg] = useState<Msg>(null);
  const del = async () => {
    setDelMsg(null);
    const r = await post("/api/delete", JSON.stringify({ scope, confirm, imports: importsToo }), "application/json");
    setDelMsg(r);
    setConfirm("");
    if (r.ok) refresh();
  };
  const refresh = () => {
    fetch("/api/info").then((r) => r.json()).then((d) => setInfo(d.db ?? null)).catch(() => setInfo(null));
  };
  useEffect(refresh, []);
  // GitHub refreshes itself while the app is open; this line says how and when it last worked.
  useEffect(() => {
    const load = () => fetch("/api/status").then((r) => r.json()).then((d) => setGh(d.github ?? null)).catch(() => setGh(null));
    load();
    const t = setInterval(load, 20000);
    return () => clearInterval(t);
  }, []);
  const sync = async () => {
    setBusy(true);
    setMsg(null);
    const r = await post("/api/github", JSON.stringify({ user, token }), "application/json");
    setMsg(r);
    setBusy(false);
    setToken("");
    if (r.ok) refresh();
  };
  const saveToken = async () => {
    setBusy(true);
    setMsg(null);
    const r = await post("/api/github-token", JSON.stringify({ token }), "application/json");
    setMsg(r);
    setBusy(false);
    setToken("");
  };
  const forgetToken = async () => {
    setBusy(true);
    setMsg(null);
    const r = await post("/api/github-token/forget", "{}", "application/json");
    setMsg(r);
    setBusy(false);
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
          <p>
            Username is enough for public activity. A token adds private repos and moves the refresh from every 15 minutes to
            every 5. It is encrypted for your Windows account and kept on this PC; the app sends it to GitHub and nowhere else.
          </p>
          <input className="d-in" placeholder="GitHub username" value={user} onChange={(e) => setUser(e.target.value)} />
          <input className="d-in" type="password" placeholder="Token (github_pat_...)" value={token} onChange={(e) => setToken(e.target.value)} />
          <button className="d-btn" disabled={busy || !user.trim()} onClick={sync}>{busy ? "Syncing…" : "Sync GitHub"}</button>
          <button className="d-btn d-btn-sm" disabled={busy || !token.trim()} onClick={saveToken}>Save token</button>
          {gh?.token_stored && (
            <button className="d-btn d-btn-sm" disabled={busy} onClick={forgetToken}>Forget token</button>
          )}
          <p className="d-note">
            {gh?.token_stored
              ? "A token is saved on this PC, encrypted for your Windows account. It is never shown again, here or anywhere."
              : "No token saved: public data only, refreshed every 15 minutes."}
          </p>
          {msg && <div className={msg.ok ? "d-ok" : "d-err"}>{msg.text}</div>}
          {gh && gh.mode !== "not set up" && (
            <div className="d-note">
              Live: {gh.mode}, every {gh.refresh_minutes} min.
              {gh.last_ok_s_ago != null ? ` Last sync ${ago(gh.last_ok_s_ago)}.` : " No sync yet."}
              {gh.busy ? " Syncing now…" : ""}
              {gh.error ? ` Problem: ${gh.error}` : ""}
            </div>
          )}
        </section>
        <SitesCard />
        <FileCard title="Add an old wrapped.db" kind="db" accept=".db,.sqlite" onDone={refresh}
          hint="Merge data from a wrapped.db you made earlier. Existing data is kept, duplicates are skipped." />
      </div>
      <section className="glass d-card d-info">
        <h2>Where your data lives</h2>
        {info ? <p><code>{String(info.path)}</code><br />{Object.entries(info).filter(([k, v]) => typeof v === "number" && k !== "last_sample_ts").map(([k, v]) => `${(v as number).toLocaleString()} ${k.replace(/_/g, " ")}`).join(" · ")}<br />Everything stays on this PC.</p> : <p>Loading…</p>}
      </section>
      <section className="glass d-card d-danger">
        <h2>Export or delete your data</h2>
        <p>Everything this app collected is in the file above. Export saves all of it as one JSON file you can keep.</p>
        <a className="d-btn" href="/api/export">Export my data (JSON)</a>
        <p>Deleting cannot be undone. Type DELETE to unlock the button.</p>
        <select className="d-in" value={scope} onChange={(e) => setScope(e.target.value)}>
          <option value="all">All collected data</option>
          <option value="screen">Screen time samples</option>
          <option value="spotify">Spotify plays</option>
          <option value="youtube">YouTube watches</option>
          <option value="github">GitHub data</option>
        </select>
        <input className="d-in" placeholder="type DELETE" value={confirm} onChange={(e) => setConfirm(e.target.value)} />
        <label className="d-check">
          <input type="checkbox" checked={importsToo} onChange={(e) => setImportsToo(e.target.checked)} /> also delete the raw copies in the imports folder
        </label>
        <button className="d-btn d-del" disabled={confirm !== "DELETE"} onClick={del}>Delete {scope === "all" ? "everything" : scope}</button>
        {delMsg && <div className={delMsg.ok ? "d-ok" : "d-err"}>{delMsg.text}</div>}
      </section>
    </div>
  );
}
