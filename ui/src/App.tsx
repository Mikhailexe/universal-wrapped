import { useEffect, useState } from "react";
import type { Item, Recap, Scope } from "./types";
import { SiteIcon } from "./SiteIcon";
import Wrapped from "./Wrapped";
import DataView from "./Data";
import TrackerPill from "./Tracker";
import StatsView from "./Stats";
import "./glass.css";

function fmtDur(s: number): string {
  s = Math.round(s);
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
  if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m`;
  if (m > 0) return `${m}m ${String(sec).padStart(2, "0")}s`;
  return `${sec}s`;
}
const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
const ago = (ts: number): string => {
  if (!ts) return "never";
  const s = Math.max(0, Date.now() / 1000 - ts);
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} hr ago`;
  return `${Math.round(s / 86400)} d ago`;
};

/** Ranked rows with a hairline magnitude bar. */
function MiniRows({ items, fmt, limit = 5 }: { items: Item[]; fmt: (v: number) => string; limit?: number }) {
  if (!items.length) return <div className="g-empty">Nothing yet</div>;
  const max = Math.max(...items.map((i) => i.value)) || 1;
  return (
    <div className="g-mini-rows">
      {items.slice(0, limit).map((it) => (
        <div className="g-mini-row" key={it.name}>
          <span title={it.name}>{it.name}</span>
          <b>{fmt(it.value)}</b>
          <div className="g-mini-bar"><i style={{ width: `${Math.max(2, Math.round((100 * it.value) / max))}%` }} /></div>
        </div>
      ))}
    </div>
  );
}

function Ring({ pct, value, sub, label, warn }: { pct: number; value: string; sub?: string; label: string; warn?: boolean }) {
  const r = 26, c = 2 * Math.PI * r;
  const off = c * (1 - Math.max(0, Math.min(1, pct)));
  return (
    <div className={`g-ring${warn ? " warn" : ""}`}>
      <svg viewBox="0 0 64 64" width="64" height="64" aria-hidden="true">
        <circle className="g-ring-track" cx="32" cy="32" r={r} />
        <circle className="g-ring-val" cx="32" cy="32" r={r} strokeDasharray={c} strokeDashoffset={off} transform="rotate(-90 32 32)" />
      </svg>
      <div className="g-ring-txt"><b>{value}</b>{sub && <span>{sub}</span>}</div>
      <div className="g-ring-lb">{label}</div>
    </div>
  );
}

function Cell({ label, value, sub, tone, mono }: { label: string; value: string; sub?: string; tone?: "ok" | "warn" | "bad"; mono?: boolean }) {
  return (
    <div className={`g-status-cell${tone && tone !== "ok" ? ` ${tone}` : ""}`}>
      <span className="g-status-lb"><i />{label}</span>
      <span className={`g-status-v${mono ? " mono" : ""}`} title={value}>{value}</span>
      {sub && <span className="g-status-sub" title={sub}>{sub}</span>}
    </div>
  );
}

const TABS: [Scope, string][] = [["week", "This week"], ["lastweek", "Last week"], ["month", "This month"], ["year", "This year"]];

export default function App() {
  const [scope, setScope] = useState<Scope>(() => (/scope=(week|lastweek|month|year)/.exec(location.hash)?.[1] as Scope) || "week");
  const [data, setData] = useState<Recap | null>(null);
  const [err, setErr] = useState("");
  const [sites, setSites] = useState<{ host: string; name: string; color: string; today_minutes: number; week_minutes: number; has_icon?: boolean }[]>([]);
  const [view, setView] = useState<"wrapped" | "dashboard" | "stats" | "data">(() => (location.hash.includes("view=data") ? "data" : location.hash.includes("view=dashboard") ? "dashboard" : location.hash.includes("view=wrapped") || /slide=/.test(location.hash) ? "wrapped" : "stats"));

  useEffect(() => {
    fetch("/api/sites").then((r) => r.json()).then((d) => setSites(d.sites ?? [])).catch(() => setSites([]));
  }, [scope]);

  useEffect(() => {
    setErr("");
    fetch(`/api/recap?scope=${scope}`)
      .then((r) => r.json())
      .then((d) => { if (d.error) throw new Error(d.error); setData(d as Recap); })
      .catch((e: Error) => setErr(`Could not load: ${e.message}`));
  }, [scope]);

  if (view === "data") return <DataView onBack={() => setView("stats")} />;

  if (view === "stats") {
    return <StatsView onData={() => setView("data")} onWrapped={() => setView("wrapped")} onDashboard={() => setView("dashboard")} />;
  }

  if (view === "wrapped") {
    return <Wrapped data={data} err={err} scope={scope} setScope={setScope} tabs={TABS} onDashboard={() => setView("dashboard")} onStats={() => setView("stats")} />;
  }

  const topApp = data?.screen.top_apps[0];
  const topShare = data && data.screen.seconds > 0 && topApp ? topApp.value / data.screen.seconds : 0;

  return (
    <div className="g-app">
      <aside className="g-rail">
        <div className="g-logo">UW</div>
        <nav className="g-src">
          <button className="on" onClick={() => setView("dashboard")} title="Dashboard">
            <span className="g-abbr">DASH</span>
            <span className="g-src-bar"><i style={{ width: "100%" }} /></span>
          </button>
          <button onClick={() => setView("stats")} title="Stats">
            <span className="g-abbr">STAT</span>
            <span className="g-src-bar"><i style={{ width: "70%" }} /></span>
          </button>
        </nav>
        <div className="g-rail-foot">
          <button onClick={() => setView("wrapped")}>Wrap</button>
          <button onClick={() => setView("data")}>Data</button>
        </div>
      </aside>

      <main className="g-main">
        <header className="g-bar">
          <h1>Universal Wrapped</h1>
          <span className="g-sub">{data?.label ?? "loading"}</span>
          <div className="g-chips">
            {TABS.map(([s, label]) => (
              <button key={s} className={`g-chip${s === scope ? " on" : ""}`} onClick={() => setScope(s)}>{label}</button>
            ))}
          </div>
          <div className="g-bar-right"><TrackerPill /></div>
        </header>

        {err && <div className="g-panel g-err">{err}</div>}

        {data && (
          <div className="g-dash-grid">
            <section className="g-panel g-span-4">
              <div className="g-head"><h3>Screen time</h3><span>{data.label}</span></div>
              <div className="g-hero-val">
                <b className="g-num g-glow">{fmtDur(data.screen.seconds)}</b>
                <span className="g-lb" style={{ marginBottom: 4 }}>{data.screen.top_apps.length} apps seen</span>
              </div>
              <div style={{ display: "flex", gap: 14, alignItems: "flex-start" }}>
                <Ring pct={topShare} value={`${Math.round(topShare * 100)}%`} sub="top app" label="share of time" warn={data.screen.seconds === 0} />
                <div style={{ flex: 1, minWidth: 0 }}>
                  <MiniRows items={data.screen.top_apps} fmt={fmtDur} limit={6} />
                </div>
              </div>
              {data.screen.seconds === 0 && (
                <div className="g-empty" style={{ marginTop: 10 }}>
                  {data.db.samples === 0
                    ? "This database has no screen-time samples. Run `wrapped track` in the project folder (same wrapped.db as below)."
                    : `No samples in this period. Last sample: ${new Date(data.db.last_sample_ts * 1000).toLocaleString()}. Is \`wrapped track\` still running?`}
                </div>
              )}
            </section>

            <section className="g-panel g-span-4">
              <div className="g-head"><h3>GitHub</h3><span>{data.github.synced ? `${data.github.events} events` : "not synced"}</span></div>
              <div className="g-hero-val">
                <b className="g-num g-glow">{data.github.synced ? plural(data.github.commits, "commit") : "-"}</b>
              </div>
              {data.github.synced ? (
                <>
                  <MiniRows items={data.github.top_repos} fmt={(v) => plural(v, "commit")} />
                  {data.github.languages.length > 0 && (
                    <div className="g-langs">
                      {data.github.languages.slice(0, 4).map((l) => <span key={l.name}>{l.name}</span>)}
                    </div>
                  )}
                </>
              ) : (
                <div className="g-empty">
                  Not synced yet. In PowerShell, in the project folder: <code>$env:GITHUB_TOKEN="your_token"</code> (optional, raises the API limit from 60 to 5000/hour) then <code>.\target\release\wrapped.exe github sync --user YOUR_GITHUB_USERNAME</code>
                </div>
              )}
            </section>

            <section className="g-panel g-span-4">
              <div className="g-head"><h3>Spotify</h3><span>{plural(data.spotify.plays, "play")}</span></div>
              <div className="g-hero-val"><b className="g-num g-glow">{fmtDur(data.spotify.ms / 1000)}</b></div>
              <MiniRows items={data.spotify.top_artists} fmt={(v) => fmtDur(v / 1000)} limit={5} />
            </section>

            <section className="g-panel g-span-4">
              <div className="g-head"><h3>YouTube</h3><span>{plural(data.youtube.videos, "video")}</span></div>
              <div className="g-hero-val"><b className="g-num g-glow">{plural(data.youtube.videos, "video")}</b></div>
              <MiniRows items={data.youtube.top_channels} fmt={(v) => plural(v, "video")} />
            </section>

            <section className="g-panel g-span-4">
              <div className="g-head"><h3>Websites</h3><span>{sites.length} tracked</span></div>
              {sites.length === 0 ? (
                <div className="g-empty">Nothing reported yet. Load the extension from the <code>extension</code> folder and the site you have in front is counted like an app.</div>
              ) : (
                <div>
                  {sites.map((s) => (
                    <div className="g-site-row" key={s.host}>
                      <SiteIcon host={s.host} name={s.name} color={s.color} hasIcon={s.has_icon} size={20} />
                      <span>{s.name}</span>
                      <b>{fmtDur(s.today_minutes * 60)} today</b>
                    </div>
                  ))}
                </div>
              )}
            </section>

            <div className="g-span-4">
              <div className="g-status cols-3">
                <Cell label="database" value={data.db.path ? data.db.path.split(/[\\/]/).pop() ?? "unknown" : "unknown"} sub={data.db.path} mono />
                <Cell label="screen samples" value={String(data.db.samples)} sub={`last ${ago(data.db.last_sample_ts)}`} tone={data.db.samples ? "ok" : "warn"} />
                <Cell label="commits" value={String(data.db.github_commits)} sub={data.github.synced ? "synced" : "not synced"} tone={data.github.synced ? "ok" : "warn"} />
                <Cell label="spotify plays" value={String(data.db.spotify_plays)} sub="imported and tracked" />
                <Cell label="youtube" value={String(data.db.youtube_watches)} sub="history and live" />
                <Cell label="sites" value={String(sites.length)} sub="extension reports" tone={sites.length ? "ok" : "warn"} />
              </div>
            </div>

            <p className="g-note g-span-12">
              Every number here is measured on this PC or imported from an export; nothing is estimated. Time the tracker was off is missing, not zero. GitHub covers your most recently pushed repos; YouTube counts videos and has no watch time.
            </p>
          </div>
        )}
      </main>
    </div>
  );
}
