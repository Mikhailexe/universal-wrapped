import { useEffect, useRef, useState } from "react";
import { Paper, Wordmark, fmtN, durText } from "./Print";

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

function Note({ m }: { m: Msg }) {
  if (!m) return null;
  return <div className={`p-msg${m.ok ? "" : " bad"}`}>{m.text}</div>;
}

/** One import, printed as a plate: what it takes, a hairline button, the outcome. */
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
    <section className="p-plate">
      <h3>{title}</h3>
      <p>{hint}</p>
      <input ref={ref} type="file" accept={accept} hidden onChange={(e) => pick(e.target.files?.[0])} />
      <button className="p-btn" disabled={busy} onClick={() => ref.current?.click()}>
        {busy ? "Importing, big files take a minute" : "Choose file"}
      </button>
      <Note m={msg} />
    </section>
  );
}

const day = (ts: number) =>
  ts ? new Date(ts * 1000).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" }) : "-";

type AwState = {
  status: { connected: boolean; error?: string; version?: string; window_buckets: string[]; afk_buckets: string[] };
  imported: { rows: number; from: number; to: number };
};

function ActivityWatch({ onDone }: { onDone: () => void }) {
  const [d, setD] = useState<AwState | null>(null);
  const [msg, setMsg] = useState<Msg>(null);
  const [busy, setBusy] = useState(false);
  const load = () =>
    fetch("/api/activitywatch")
      .then((r) => r.json())
      .then((j: AwState) => setD(j))
      .catch(() => setD(null));
  useEffect(() => {
    load();
  }, []);
  const run = async () => {
    setBusy(true);
    const r = await post("/api/activitywatch/import", JSON.stringify({ days: 30 }), "application/json");
    setBusy(false);
    setMsg({ ok: r.ok, text: r.text });
    load();
    onDone();
  };
  const st = d?.status;
  const im = d?.imported;
  return (
    <div className="p-plate" style={{ marginTop: 14 }}>
      <h3>ActivityWatch</h3>
      <p>
        A free app that runs on this PC and keeps its own history of the window in front, including the time before Universal
        Wrapped was installed. Importing it fills that gap. Where both recorded the same minute this app's own tracker wins, and
        the stretches you were away from the keyboard are left out.
      </p>
      <div className="p-kvrow">
        <div className="p-kv">
          <span className="k">Local app</span>
          <i className="lead" />
          <span className="v" style={{ fontSize: 12 }}>
            {st ? (st.connected ? `answering${st.version ? `, version ${st.version}` : ""}` : "not found") : "-"}
          </span>
        </div>
      </div>
      {st && !st.connected && (
        <div className="note">
          {st.error ? `${st.error}. ` : "Nothing answered on port 5600. "}
          ActivityWatch is a separate free app from activitywatch.net; it has to be installed and running on this PC.
        </div>
      )}
      {im && im.rows > 0 && (
        <div className="p-kvrow">
          <div className="p-kv">
            <span className="k">Imported</span>
            <i className="lead" />
            <span className="v p-num" style={{ fontSize: 14 }}>{fmtN(im.rows)}</span>
          </div>
          <div className="note">
            window changes, {day(im.from)} to {day(im.to)}
          </div>
        </div>
      )}
      <div className="p-formrow">
        <button className="p-btn" disabled={busy || !st?.connected} onClick={run}>
          {busy ? "Importing" : "Import the last 30 days"}
        </button>
      </div>
      <Note m={msg} />
    </div>
  );
}

type AppRow = { key: string; name: string; auto: string; secs: number; renamed: boolean };
type AppData = { apps: AppRow[]; total_secs: number; distinct: number };

function AppNames() {
  const [d, setD] = useState<AppData | null>(null);
  const load = () =>
    fetch("/api/apps")
      .then((r) => r.json())
      .then((j: AppData) => setD(j))
      .catch(() => setD(null));
  useEffect(() => {
    load();
  }, []);
  const rename = async (key: string, name: string) => {
    await post("/api/app-names", JSON.stringify({ app: key, name }), "application/json");
    load();
  };
  const apps = d?.apps ?? [];
  return (
    <section className="p-sec p-wide">
      <div className="p-sechead">
        <span className="p-lb">04 / App names</span>
        <span className="p-lb p-lb-2">{d ? `${d.distinct} apps in 30 days` : ""}</span>
      </div>
      <p className="p-lede" style={{ marginTop: 0 }}>
        The tracker records the process behind the window in front. A Store app reports a package identity instead of a name, and a
        window that belongs to a Windows host process is resolved to the app inside it. Type over any name here and it is used
        everywhere, in this list and on every page.
      </p>
      {d && apps.length === 0 && (
        <div className="p-gap">
          <b>No apps recorded yet.</b> The tracker writes a sample every few seconds while this PC is in use.
        </div>
      )}
      {apps.map((a, i) => (
        <div className="p-listrow" key={a.key}>
          <span className="p-num" style={{ width: 26, fontSize: 11, color: "var(--faint)" }}>{String(i + 1).padStart(2, "0")}</span>
          <div className="nm">
            <input
              className="p-in"
              style={{ fontSize: 13.5, padding: "3px 0", borderBottom: "1px dotted var(--l3)" }}
              defaultValue={a.name}
              onBlur={(e) => {
                const v = e.target.value.trim();
                if (v && v !== a.name) rename(a.key, v);
              }}
            />
            <span className="s">
              {a.key} · {durText(a.secs * 1000)}
              {a.renamed ? ` · your name, process calls it ${a.auto}` : ""}
            </span>
          </div>
          {a.renamed && (
            <button className="p-btn p-btn-sm" onClick={() => rename(a.key, "")} title="Go back to the name worked out from the process">
              Reset
            </button>
          )}
        </div>
      ))}
      <MediaProbe />
    </section>
  );
}

/** What the Windows media session reports, line by line. Read-only: it exists so a browser that
 *  plays something but reports nothing can be told apart from one that reports the wrong thing. */
function MediaProbe() {
  const [lines, setLines] = useState<string[]>([]);
  const [err, setErr] = useState("");
  const load = () =>
    fetch("/api/media")
      .then((r) => r.json())
      .then((d) => { setLines(d.lines ?? []); setErr(d.error ?? ""); })
      .catch((e: Error) => setErr(e.message));
  useEffect(() => { load(); }, []);
  return (
    <div className="p-note">
      <b>Media session.</b> What Windows reports right now, one line per player.{" "}
      <button className="p-btn p-btn-sm" onClick={load}>Read again</button>
      {err && <p className="p-empty">{err}</p>}
      {lines.map((l, i) => (
        <p key={i} className="p-mono" style={{ margin: "5px 0 0", fontSize: 10.5, lineHeight: 1.5, overflowWrap: "anywhere" }}>{l}</p>
      ))}
    </div>
  );
}

type Site = { host: string; name: string; color: string; today_minutes: number; week_minutes: number; last_seen_s_ago: number | null; has_icon?: boolean; icon_at?: string | null };
type SiteData = { sites: Site[]; seen: { host: string; week_minutes: number }[]; extension_reports: number; port?: number };

function Sites() {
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
    <section className="p-sec p-wide">
      <div className="p-sechead">
        <span className="p-lb">03 / Websites</span>
        <span className="p-lb p-lb-2">{sites.length} tracked{d ? ` · ${d.extension_reports} reports` : ""}</span>
      </div>
      <p className="p-lede" style={{ marginTop: 0 }}>
        The browser extension reports the site you have in front, so it can be counted like an app. It sends the address and the title to
        this app only; page contents are never read.
      </p>
      <div className="p-gap">
        <b>{d && d.extension_reports > 0 ? "The extension is reporting." : "Nothing reported yet."}</b> The extension comes with this
        app, so the download always matches the version you have and needs no network.
        <div className="p-formrow" style={{ marginTop: 10 }}>
          <a className="p-btn p-btn-sm" href="/extension.zip" download>
            Download the extension (zip)
          </a>
        </div>
        <p style={{ margin: "10px 0 0" }}>
          Unzip it, open your browser's extensions page (<code>chrome://extensions</code> or <code>edge://extensions</code>), turn on
          Developer mode, choose Load unpacked and pick the unzipped folder. Plain files, no build step, no store account. It sends
          the site you have in front to this app on this PC and nowhere else.
        </p>
        {d && d.port ? (
          <p style={{ margin: "6px 0 0" }}>
            This app answers the extension on port <code>{d.port}</code>. The extension finds it on its own; if it ever says it cannot,
            type that port in the extension's popup and press Save port.
          </p>
        ) : null}
      </div>
      {sites.map((s) => (
        <div className="p-listrow" key={s.host}>
          <i className="p-swatch" style={{ background: s.color }} />
          <div className="nm">
            <input
              className="p-in"
              style={{ fontSize: 13.5, padding: "3px 0", borderBottom: "1px dotted var(--l3)" }}
              defaultValue={s.name}
              onBlur={(e) => {
                const v = e.target.value.trim();
                if (v && v !== s.name) save(s, { name: v });
              }}
            />
            <span className="s">{s.host} · {s.today_minutes} min today · {s.week_minutes} min in 7 days</span>
          </div>
          <input className="p-swatch-input" type="color" defaultValue={s.color} onChange={(e) => save(s, { color: e.target.value })} title="Colour for this site" />
          <button className="p-btn p-btn-sm" onClick={() => drop(s.host)} title="Stop tracking this site">Remove</button>
        </div>
      ))}
      {seen.length > 0 && (
        <>
          <div className="p-lb p-lb-2" style={{ marginTop: 16 }}>Seen but not tracked</div>
          {seen.map((h) => (
            <div className="p-listrow" key={h.host}>
              <i className="p-swatch" style={{ border: "1px solid var(--l3)" }} />
              <div className="nm">
                <div className="t">{h.host}</div>
                <span className="s">{h.week_minutes} min in 7 days</span>
              </div>
              <button className="p-btn p-btn-sm" onClick={() => track(h.host)}>Track</button>
            </div>
          ))}
        </>
      )}
    </section>
  );
}

export default function DataView({ go }: { go: (v: "stats" | "dashboard" | "wrapped" | "data") => void }) {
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
  const del = async () => {
    setDelMsg(null);
    const r = await post("/api/delete", JSON.stringify({ scope, confirm, imports: importsToo }), "application/json");
    setDelMsg(r);
    setConfirm("");
    if (r.ok) refresh();
  };

  return (
    <Paper view="data" go={go}>
      <div className="p-mast">
        <div>
          <span className="p-lb">Page 04 / The press</span>
          <h1 className="p-disp">Data</h1>
          <p className="p-ital">what comes in, and what never leaves</p>
        </div>
        <div>
          <p style={{ margin: 0, fontSize: 12, lineHeight: 1.6, color: "var(--faint)" }}>
            Imports are read once and written into one SQLite file on this PC. Nothing is uploaded, and there is no account to sign in to.
            The tracker is the only source of live data, so its state sits in the top bar on every page.
          </p>
        </div>
      </div>

      <section className="p-sec p-wide">
        <div className="p-sechead">
          <span className="p-lb">01 / Imports</span>
          <span className="p-lb p-lb-2">read once, kept locally</span>
        </div>
        <div className="p-grid3">
          <FileCard title="Spotify export" kind="spotify" accept=".zip,.json" onDone={refresh}
            hint="Your Extended streaming history download from Spotify (my_spotify_data.zip). Pick the ZIP as it is." />
          <FileCard title="YouTube watch history" kind="youtube" accept=".zip,.json,.html" onDone={refresh}
            hint="Google Takeout, YouTube, watch-history (.json or .html), or the whole Takeout ZIP." />
          <FileCard title="An older wrapped.db" kind="db" accept=".db,.sqlite" onDone={refresh}
            hint="Merge data from a wrapped.db you made earlier. Existing data is kept, duplicates are skipped." />
        </div>
        <ActivityWatch onDone={refresh} />
      </section>

      <section className="p-sec p-wide">
        <div className="p-sechead">
          <span className="p-lb">02 / GitHub</span>
          <span className="p-lb p-lb-2">{gh?.token_stored ? "token saved on this PC" : "public data only"}</span>
        </div>
        <div className="p-grid2">
          <div>
            <p className="p-lede" style={{ marginTop: 0 }}>
              A username is enough for public activity. A token adds private repos and moves the refresh from every 15 minutes to every 5.
              It is encrypted for your Windows account and kept on this PC; the app sends it to GitHub and nowhere else.
            </p>
            <div style={{ marginTop: 14 }}>
              <input className="p-in" placeholder="GitHub username" value={user} onChange={(e) => setUser(e.target.value)} />
              <input className="p-in" style={{ marginTop: 10 }} type="password" placeholder="Token (github_pat_...)" value={token} onChange={(e) => setToken(e.target.value)} />
            </div>
            <div className="p-formrow">
              <button className="p-btn" disabled={busy || !user.trim()} onClick={sync}>{busy ? "Syncing" : "Sync GitHub"}</button>
              <button className="p-btn p-btn-sm" disabled={busy || !token.trim()} onClick={saveToken}>Save token</button>
              {gh?.token_stored && <button className="p-btn p-btn-sm" disabled={busy} onClick={forgetToken}>Forget token</button>}
            </div>
            <Note m={msg} />
          </div>
          <div>
            <div className="p-kvrow">
              <div className="p-kv">
                <span className="k">Mode</span>
                <i className="lead" />
                <span className="v p-num" style={{ fontSize: 14 }}>{gh ? gh.mode : "-"}</span>
              </div>
              <div className="note">Refresh every {gh?.refresh_minutes ?? 15} min while the app is open.</div>
            </div>
            <div className="p-kvrow">
              <div className="p-kv">
                <span className="k">Last sync</span>
                <i className="lead" />
                <span className="v p-num" style={{ fontSize: 14 }}>{gh?.last_ok_s_ago != null ? ago(gh.last_ok_s_ago) : "never"}</span>
              </div>
              {gh?.error && <div className="note" style={{ color: "var(--acc)" }}>{gh.error}</div>}
            </div>
            <div className="p-kvrow">
              <div className="p-kv">
                <span className="k">Token</span>
                <i className="lead" />
                <span className="v" style={{ fontSize: 12 }}>{gh?.token_stored ? "saved" : "none"}</span>
              </div>
              <div className="note">
                {gh?.token_stored
                  ? "Encrypted for your Windows account. It is never shown again, here or anywhere."
                  : "Public data only, refreshed every 15 minutes."}
              </div>
            </div>
          </div>
        </div>
      </section>

      <Sites />

      <AppNames />

      <section className="p-sec p-wide">
        <div className="p-sechead">
          <span className="p-lb">05 / The file</span>
          <span className="p-lb p-lb-2">everything stays on this PC</span>
        </div>
        {info ? (
          <>
            <div className="p-kvrow">
              <div className="p-kv">
                <span className="k">Location</span>
                <i className="lead" />
                <span className="v p-mono" style={{ fontSize: 11.5 }}>{String(info.path)}</span>
              </div>
            </div>
            <div className="p-grid3" style={{ marginTop: 12 }}>
              {Object.entries(info)
                .filter(([k, v]) => typeof v === "number" && k !== "last_sample_ts")
                .map(([k, v]) => (
                  <div className="p-kvrow" key={k} style={{ borderBottom: 0 }}>
                    <div className="p-kv">
                      <span className="k">{k.replace(/_/g, " ")}</span>
                      <i className="lead" />
                      <span className="v p-num" style={{ fontSize: 14 }}>{fmtN(v as number)}</span>
                    </div>
                  </div>
                ))}
            </div>
          </>
        ) : (
          <div className="p-empty">Loading…</div>
        )}
      </section>

      <section className="p-sec p-wide">
        <div className="p-sechead">
          <span className="p-lb">06 / Export or delete</span>
          <span className="p-lb p-lb-2">deleting cannot be undone</span>
        </div>
        <div className="p-grid2">
          <div>
            <p className="p-lede" style={{ marginTop: 0 }}>
              Everything this app collected is in the file above. Export saves all of it as one JSON file you can keep, open and read.
            </p>
            <div className="p-formrow">
              <a className="p-btn" href="/api/export">Export my data (JSON)</a>
            </div>
          </div>
          <div className="p-plate" style={{ borderColor: "var(--acc)" }}>
            <h3>Delete</h3>
            <p>Type DELETE to unlock the button. This removes rows from the file above; the export is the only copy you can keep.</p>
            <select className="p-sel" value={scope} onChange={(e) => setScope(e.target.value)}>
              <option value="all">All collected data</option>
              <option value="screen">Screen time samples</option>
              <option value="spotify">Spotify plays</option>
              <option value="youtube">YouTube watches</option>
              <option value="github">GitHub data</option>
            </select>
            <input className="p-in" style={{ marginTop: 10 }} placeholder="type DELETE" value={confirm} onChange={(e) => setConfirm(e.target.value)} />
            <label className="p-lb" style={{ display: "flex", gap: 8, alignItems: "center", marginTop: 12, textTransform: "none", letterSpacing: "0.02em", fontFamily: '"Space Grotesk", system-ui, sans-serif', fontSize: 11.5 }}>
              <input type="checkbox" checked={importsToo} onChange={(e) => setImportsToo(e.target.checked)} /> also delete the raw copies in the imports folder
            </label>
            <div className="p-formrow">
              <button className="p-btn p-btn-acc" disabled={confirm !== "DELETE"} onClick={del}>Delete {scope === "all" ? "everything" : scope}</button>
            </div>
            <Note m={delMsg} />
          </div>
        </div>
      </section>

      <div className="p-foot">
        <p><span className="p-lb">Where it lives</span>One SQLite file on this PC. The desktop app uses wrapped.db next to the exe when there is one, otherwise the file under AppData.</p>
        <p><span className="p-lb">What is sent</span>GitHub requests go to GitHub and nowhere else. The extension posts the site in front to this app only. Nothing else leaves the machine.</p>
        <p><span className="p-lb">Imports</span>Read once, written into the database. The raw copies stay in the imports folder until you delete them here.</p>
        <p><span className="p-lb">Not available</span>Watch time on YouTube, app time before the tracker started unless it came from ActivityWatch, and anything done on another device.</p>
      </div>

      <Wordmark />
    </Paper>
  );
}
