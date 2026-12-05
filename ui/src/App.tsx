import { useEffect, useState } from "react";
import type { Item, Recap, Scope } from "./types";
import { SiteIcon } from "./SiteIcon";
import Wrapped from "./Wrapped";
import DataView from "./Data";
import TrackerPill from "./Tracker";
import StatsView from "./Stats";

function fmtDur(s: number): string {
  s = Math.round(s);
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
  if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m`;
  if (m > 0) return `${m}m ${String(sec).padStart(2, "0")}s`;
  return `${sec}s`;
}
const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;

function Rows({ items, fmt }: { items: Item[]; fmt: (v: number) => string }) {
  if (!items.length) return <div className="empty">Nothing yet</div>;
  const max = Math.max(...items.map((i) => i.value)) || 1;
  return (
    <div>
      {items.map((it) => (
        <div className="row" key={it.name}>
          <div className="top">
            <span className="name">{it.name}</span>
            <span className="val">{fmt(it.value)}</span>
          </div>
          <div className="bar"><i style={{ width: `${Math.max(3, Math.round((100 * it.value) / max))}%` }} /></div>
        </div>
      ))}
    </div>
  );
}

function Card({ title, big, children }: { title: string; big: string; children: React.ReactNode }) {
  return (
    <section className="card">
      <h2>{title}</h2>
      <div className="big">{big}</div>
      {children}
    </section>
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

  return (
    <>
      <header className="glass">
        <h1>Universal Wrapped</h1>
        <div className="tabs">
          <button className="wrapped-btn" onClick={() => setView("wrapped")}>Wrapped</button>
          <button className="wrapped-btn" onClick={() => setView("stats")}>Stats</button>
          <button className="wrapped-btn" onClick={() => setView("data")}>Data</button>
          {TABS.map(([s, label]) => (
            <button key={s} className={s === scope ? "on" : ""} onClick={() => setScope(s)}>{label}</button>
          ))}
          <TrackerPill />
        </div>
      </header>
      <div id="label">{data?.label}</div>
      {err && <div id="err">{err}</div>}
      {data && (
        <main>
          <Card title="Screen time" big={fmtDur(data.screen.seconds)}>
            <Rows items={data.screen.top_apps} fmt={fmtDur} />
            {data.screen.seconds === 0 && (
              <div className="empty hint">
                {data.db.samples === 0
                  ? "This database has no screen-time samples. Run `wrapped track` in the project folder (same wrapped.db as below)."
                  : `No samples in this period. Last sample: ${new Date(data.db.last_sample_ts * 1000).toLocaleString()}. Is \`wrapped track\` still running?`}
              </div>
            )}
          </Card>
          <Card title="GitHub" big={data.github.synced ? plural(data.github.commits, "commit") : "-"}>
            {data.github.synced ? (
              <>
                <Rows items={data.github.top_repos} fmt={(v) => plural(v, "commit")} />
                {data.github.languages.length > 0 && (
                  <div className="empty langs">Languages: {data.github.languages.slice(0, 3).map((l) => l.name).join(", ")}</div>
                )}
              </>
            ) : (
              <div className="empty">Not synced yet. In PowerShell, in the project folder: <code>$env:GITHUB_TOKEN="your_token"</code> (optional, raises the API limit from 60 to 5000/hour) then <code>.\target\release\wrapped.exe github sync --user YOUR_GITHUB_USERNAME</code></div>
            )}
          </Card>
          <Card title="Spotify" big={fmtDur(data.spotify.ms / 1000)}>
            <Rows items={data.spotify.top_artists} fmt={(v) => fmtDur(v / 1000)} />
          </Card>
          <Card title="YouTube" big={plural(data.youtube.videos, "video")}>
            <Rows items={data.youtube.top_channels} fmt={(v) => plural(v, "video")} />
          </Card>
          {sites.length > 0 && (
            <Card title="Websites" big={`${sites.length} tracked`}>
              {sites.map((s) => (
                <div className="site-line" key={s.host}>
                  <SiteIcon host={s.host} name={s.name} color={s.color} hasIcon={s.has_icon} size={22} />
                  <span className="site-name-txt">{s.name}</span>
                  <span className="site-min">{fmtDur(s.today_minutes * 60)} today</span>
                </div>
              ))}
            </Card>
          )}
        </main>
      )}
      {data && (
        <footer>
          Database: <code>{data.db.path}</code> · {data.db.samples} screen samples · {data.db.github_commits} commits · {data.db.spotify_plays} Spotify plays · {data.db.youtube_watches} YouTube videos
        </footer>
      )}
    </>
  );
}
