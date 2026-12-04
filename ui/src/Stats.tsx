import { useEffect, useState } from "react";
import type { Period, RankRow, Stats } from "./types";
import "./stats.css";

const PERIODS: [Period, string][] = [
  ["today", "Today"], ["week", "This week"], ["month", "This month"], ["lastmonth", "Last month"],
  ["4weeks", "Last 4 weeks"], ["6months", "Last 6 months"], ["year", "This year"], ["all", "All time"],
];
const fmtN = (n: number) => Math.round(n).toLocaleString("en-US");
function dur(ms: number): { big: string; small: string } {
  const m = Math.round(ms / 60000), h = Math.floor(m / 60);
  return h > 0 ? { big: String(h), small: `h ${String(m % 60).padStart(2, "0")}m` } : { big: String(m), small: "m" };
}
const durText = (ms: number) => { const d = dur(ms); return `${d.big}${d.small}`; };
const hourLabel = (h: number) => (h === 0 ? "12 am" : h < 12 ? `${h} am` : h === 12 ? "12 pm" : `${h - 12} pm`);
function ago(ts: number): string {
  const s = Math.max(0, Date.now() / 1000 - ts);
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} hr ago`;
  return `${Math.round(s / 86400)} d ago`;
}

type Tab = "tracks" | "artists" | "albums";

function Kpi({ label, big, small, note }: { label: string; big: string; small?: string; note?: string }) {
  return (
    <div className="s-kpi glass">
      <div className="s-kl">{label}</div>
      <div className="s-kb">{big}<span>{small}</span></div>
      <div className="s-kn">{note ?? "\u00a0"}</div>
    </div>
  );
}

function Bars({ values, labels, accent }: { values: number[]; labels: string[]; accent: number | null }) {
  const max = Math.max(...values, 1);
  return (
    <div>
      <div className="s-bars">
        {values.map((v, i) => (
          <div key={i} className="s-barcol" title={`${labels[i]}: ${durText(v)}`}>
            <i className={i === accent ? "hot" : ""} style={{ height: `${Math.max(v > 0 ? 4 : 1, (100 * v) / max)}%` }} />
          </div>
        ))}
      </div>
    </div>
  );
}

export default function StatsView({ onWrapped, onDashboard }: { onWrapped: () => void; onDashboard: () => void }) {
  const [period, setPeriod] = useState<Period>(() => (/period=(\w+)/.exec(location.hash)?.[1] as Period) || "week");
  const [d, setD] = useState<Stats | null>(null);
  const [err, setErr] = useState("");
  const [tab, setTab] = useState<Tab>(() => (/tab=(tracks|artists|albums)/.exec(location.hash)?.[1] as Tab) || "tracks");
  const [rankBy, setRankBy] = useState<"plays" | "ms">("plays");

  useEffect(() => {
    setErr("");
    fetch(`/api/stats?period=${period}`).then((r) => r.json())
      .then((x) => { if (x.error) throw new Error(x.error); setD(x as Stats); })
      .catch((e: Error) => setErr(`Could not load: ${e.message}`));
  }, [period]);

  const rows: RankRow[] = d ? [...d[tab]].sort((a, b) => (rankBy === "plays" ? b.plays - a.plays || b.ms - a.ms : b.ms - a.ms || b.plays - a.plays)).slice(0, 10) : [];
  const top = rows.length ? (rankBy === "plays" ? rows[0].plays : rows[0].ms) || 1 : 1;
  const k = d?.kpi;
  const t = k ? dur(k.ms) : { big: "-", small: "" };
  const wd = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

  return (
    <div className="s-page th-spotify">
      <header className="glass s-head">
        <h1>Listening Stats</h1>
        <div className="s-periods">
          {PERIODS.map(([p, l]) => (
            <button key={p} className={p === period ? "on" : ""} onClick={() => setPeriod(p)}>{l}</button>
          ))}
        </div>
        <div className="s-nav">
          <button onClick={onWrapped}>Wrapped</button>
          <button onClick={onDashboard}>Dashboard</button>
        </div>
      </header>
      {err && <div className="s-err">{err}</div>}
      {d && k && (
        <>
          <section className="s-kpis">
            <Kpi label={`Listening time · ${d.label}`} big={t.big} small={t.small}
              note={k.change_pct === null ? "no earlier period to compare" : `${k.change_pct >= 0 ? "▲" : "▼"} ${Math.abs(k.change_pct)}% vs the previous period`} />
            <Kpi label="Plays" big={fmtN(k.plays)} note="tracks played" />
            <Kpi label="Artists" big={fmtN(k.artists)} note="different artists" />
            <Kpi label="Tracks" big={fmtN(k.tracks)} note="different songs" />
            <Kpi label="Peak hour" big={k.peak_hour === null ? "-" : hourLabel(k.peak_hour)} note="most listening" />
          </section>

          <div className="s-grid">
            <section className="glass s-table">
              <div className="s-tabs">
                <div>
                  {(["tracks", "artists", "albums"] as Tab[]).map((x) => (
                    <button key={x} className={x === tab ? "on" : ""} onClick={() => setTab(x)}>{x[0].toUpperCase() + x.slice(1)}</button>
                  ))}
                </div>
                <div className="s-rankby">
                  Rank by
                  <button className={rankBy === "plays" ? "on" : ""} onClick={() => setRankBy("plays")}>Plays</button>
                  <button className={rankBy === "ms" ? "on" : ""} onClick={() => setRankBy("ms")}>Time</button>
                </div>
              </div>
              {rows.length === 0 ? (
                <div className="s-empty">No Spotify plays in this period. Import your export: <code>wrapped spotify import PATH</code></div>
              ) : (
                <table>
                  <thead><tr><th>#</th><th>{tab === "tracks" ? "Track" : tab === "artists" ? "Artist" : "Album"}</th><th className="r">Plays</th><th className="r">Time</th></tr></thead>
                  <tbody>
                    {rows.map((r, i) => (
                      <tr key={r.name + r.sub}>
                        <td className="pos">{i + 1}</td>
                        <td>
                          <div className="nm">{r.name}</div>
                          {r.sub && <div className="sb">{r.sub}</div>}
                          <div className="rb"><i style={{ width: `${Math.max(3, (100 * (rankBy === "plays" ? r.plays : r.ms)) / top)}%` }} /></div>
                        </td>
                        <td className="r">{fmtN(r.plays)}</td>
                        <td className="r">{durText(r.ms)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              <div className="s-foot">Top {rows.length}, ranked by {rankBy === "plays" ? "plays" : "time"}</div>
            </section>

            <aside className="s-side">
              <section className="glass s-panel">
                <h3>By hour <span>busiest at {k.peak_hour === null ? "-" : hourLabel(k.peak_hour)}</span></h3>
                <Bars values={d.by_hour} labels={d.by_hour.map((_, h) => hourLabel(h))} accent={k.peak_hour} />
                <div className="s-axis"><span>12 am</span><span>12 pm</span><span>11 pm</span></div>
              </section>
              <section className="glass s-panel">
                <h3>By weekday</h3>
                <Bars values={d.by_weekday} labels={wd} accent={d.by_weekday.indexOf(Math.max(...d.by_weekday))} />
                <div className="s-axis wk">{wd.map((w) => <span key={w}>{w}</span>)}</div>
              </section>
              <section className="glass s-panel">
                <h3>Last 26 weeks</h3>
                <Heat days={d.heatmap.days} />
                <div className="s-foot">{d.heatmap.days_with_music} of {d.heatmap.total_days} days had music</div>
              </section>
            </aside>
          </div>

          <section className="glass s-recent">
            <h3>Recently played</h3>
            {d.recent.length === 0 ? <div className="s-empty">Nothing yet</div> : (
              <div className="s-rail">
                {d.recent.map((r, i) => (
                  <div key={i} className="s-rc"><b>{r.track}</b><span>{r.artist}</span><em>{ago(r.ts)}</em></div>
                ))}
              </div>
            )}
          </section>

          <section className="glass s-other">
            <h3>Beyond music · {d.label}</h3>
            <div>
              <span>Screen time <b>{d.other.screen_secs > 0 ? durText(d.other.screen_secs * 1000) : "no data"}</b></span>
              <span>YouTube <b>{d.other.youtube_videos > 0 ? `${d.other.youtube_videos} videos` : "no data"}</b></span>
              <span>GitHub <b>{d.other.github_commits > 0 ? `${d.other.github_commits} commits` : "no data"}</b></span>
            </div>
          </section>
          <p className="s-note">Source: your Spotify export (plays under 30 seconds count as skips and are left out). The export has no genre, cover art or earnings data, so those are not shown.</p>
        </>
      )}
    </div>
  );
}

function Heat({ days }: { days: { date: string; ms: number }[] }) {
  const max = Math.max(...days.map((x) => x.ms), 1);
  // columns are weeks (Monday first); days[0] is a Monday
  const cols: { date: string; ms: number }[][] = [];
  for (let i = 0; i < days.length; i += 7) cols.push(days.slice(i, i + 7));
  return (
    <div className="s-heat">
      {cols.map((c, ci) => (
        <div key={ci}>
          {c.map((x) => {
            const lvl = x.ms === 0 ? 0 : Math.min(4, 1 + Math.floor((3.999 * x.ms) / max));
            return <i key={x.date} className={`l${lvl}`} title={`${x.date}: ${x.ms ? durText(x.ms) : "no music"}`} />;
          })}
        </div>
      ))}
    </div>
  );
}
