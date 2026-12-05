import { useEffect, useRef, useState } from "react";
import type { Period, RankRow, Source, Stats, Tab } from "./types";
import TrackerPill from "./Tracker";
import "./stats.css";

const PERIODS: [Period, string][] = [
  ["today", "Today"], ["week", "This week"], ["month", "This month"], ["lastmonth", "Last month"],
  ["4weeks", "Last 4 weeks"], ["6months", "Last 6 months"], ["year", "This year"], ["all", "All time"],
];
const SOURCES: [Source, string][] = [["spotify", "Spotify"], ["youtube", "YouTube"], ["github", "GitHub"], ["screen", "Screen time"]];
const TITLES: Record<Source, string> = { spotify: "Listening Stats", youtube: "Watch Stats", github: "Contribution Stats", screen: "Screen Time Stats" };
const THEMES: Record<Source, string> = { spotify: "th-spotify", youtube: "th-youtube", github: "th-github", screen: "th-screen" };
const SRC_NAME: Record<Source, string> = { spotify: "Spotify", youtube: "YouTube", github: "GitHub", screen: "screen time" };
const day = (s: string | null | undefined) => (s ? s.slice(0, 10) : "?");

const fmtN = (n: number) => Math.round(n).toLocaleString("en-US");
function dur(ms: number): { big: string; small: string } {
  const m = Math.round(ms / 60000), h = Math.floor(m / 60);
  return h > 0 ? { big: String(h), small: `h ${String(m % 60).padStart(2, "0")}m` } : { big: String(m), small: "m" };
}
const durText = (ms: number) => { const d = dur(ms); return `${d.big}${d.small}`; };
const hourLabel = (h: number) => (h === 0 ? "12 am" : h < 12 ? `${h} am` : h === 12 ? "12 pm" : `${h - 12} pm`);
const bytes = (b: number) => (b >= 1e6 ? `${(b / 1e6).toFixed(1)} MB` : b >= 1e3 ? `${(b / 1e3).toFixed(1)} KB` : `${b} B`);
function fmtWeight(kind: Tab["weight_kind"], v: number): string {
  if (kind === "ms") return durText(v);
  if (kind === "secs") return durText(v * 1000);
  if (kind === "bytes") return bytes(v);
  return "";
}
function fmtValue(kind: Stats["value_kind"], v: number): string {
  return kind === "ms" ? durText(v) : kind === "secs" ? durText(v * 1000) : `${fmtN(v)}`;
}
function ago(ts: number): string {
  const s = Math.max(0, Date.now() / 1000 - ts);
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} hr ago`;
  return `${Math.round(s / 86400)} d ago`;
}

const STATIC = /static/.test(location.hash);
const reduced = () => STATIC || (typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches);

/** Counts from 0 up to `to` (integer part) with an ease-out curve. */
function Count({ to }: { to: number }) {
  const [v, setV] = useState(reduced() ? to : 0);
  const raf = useRef(0);
  useEffect(() => {
    if (reduced() || to === 0) { setV(to); return; }
    const t0 = performance.now(), dur = 900;
    const tick = (t: number) => {
      const k = Math.min(1, (t - t0) / dur);
      setV(Math.round(to * (1 - Math.pow(1 - k, 3))));
      if (k < 1) raf.current = requestAnimationFrame(tick);
    };
    raf.current = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf.current);
  }, [to]);
  return <>{fmtN(v)}</>;
}

function Kpi({ label, value, kind, note, idx }: Stats["kpis"][number] & { idx: number }) {
  let big: React.ReactNode = "-", small = "";
  if (value !== null) {
    if (kind === "ms") { const d = dur(value); big = <Count to={Number(d.big)} />; small = d.small; }
    else if (kind === "hour") big = hourLabel(value);
    else { big = <Count to={value} />; small = kind === "days" ? " days" : ""; }
  }
  return (
    <div className="s-kpi glass" style={{ ["--i" as string]: idx }}>
      <div className="s-kl">{label}</div>
      <div className="s-kb">{big}<span>{small}</span></div>
      <div className="s-kn">{note ?? "\u00a0"}</div>
    </div>
  );
}

function Bars({ values, labels, accent, fmt }: { values: number[]; labels: string[]; accent: number | null; fmt: (v: number) => string }) {
  const max = Math.max(...values, 1);
  return (
    <div className="s-bars">
      {values.map((v, i) => (
        <div key={i} className="s-barcol" title={`${labels[i]}: ${fmt(v)}`}>
          <i className={i === accent ? "hot" : ""} style={{ ["--i" as string]: i, height: `${Math.max(v > 0 ? 4 : 1, (100 * v) / max)}%` }} />
        </div>
      ))}
    </div>
  );
}

function Heat({ days, fmt }: { days: { date: string; v: number }[]; fmt: (v: number) => string }) {
  const max = Math.max(...days.map((x) => x.v), 1);
  const cols: typeof days[] = [];
  for (let i = 0; i < days.length; i += 7) cols.push(days.slice(i, i + 7));
  return (
    <div className="s-heat">
      {cols.map((c, ci) => (
        <div key={ci} style={{ ["--c" as string]: ci }}>
          {c.map((x) => {
            const lvl = x.v === 0 ? 0 : Math.min(4, 1 + Math.floor((3.999 * x.v) / max));
            return <i key={x.date} className={`l${lvl}`} title={`${x.date}: ${x.v ? fmt(x.v) : "nothing"}`} />;
          })}
        </div>
      ))}
    </div>
  );
}

const hashGet = (re: RegExp) => re.exec(location.hash)?.[1];

export default function StatsView({ onWrapped, onDashboard, onData }: { onWrapped: () => void; onDashboard: () => void; onData: () => void }) {
  const [source, setSource] = useState<Source>(() => (hashGet(/source=(spotify|youtube|github|screen)/) as Source) || "spotify");
  const [period, setPeriod] = useState<Period>(() => (hashGet(/period=(\w+)/) as Period) || "week");
  const [d, setD] = useState<Stats | null>(null);
  const [err, setErr] = useState("");
  const [tabIdx, setTabIdx] = useState(() => Number(hashGet(/tab=(\d)/) ?? 0));
  const [rankBy, setRankBy] = useState<"count" | "weight">("count");

  useEffect(() => {
    setErr("");
    fetch(`/api/stats?source=${source}&period=${period}`).then((r) => r.json())
      .then((x) => { if (x.error) throw new Error(x.error); setD(x as Stats); })
      .catch((e: Error) => setErr(`Could not load: ${e.message}`));
  }, [source, period]);

  const tab: Tab | undefined = d ? d.tabs[Math.min(tabIdx, d.tabs.length - 1)] : undefined;
  const both = !!tab && tab.count_label !== null && tab.weight_kind !== null;
  const by: "count" | "weight" = !tab ? "count" : tab.count_label === null ? "weight" : tab.weight_kind === null ? "count" : rankBy;
  const rows: RankRow[] = tab ? [...tab.rows].sort((a, b) => b[by] - a[by] || b.count - a.count || b.weight - a.weight).slice(0, 10) : [];
  const top = rows.length ? rows[0][by] || 1 : 1;
  const wd = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const peak = d && d.by_hour.some((v) => v > 0) ? d.by_hour.indexOf(Math.max(...d.by_hour)) : null;
  const o = d?.other;
  const vk = d?.value_kind ?? "count";
  const valueNoun = vk === "count" ? (source === "github" ? "commits" : "videos") : "time";

  return (
    <div className={`s-page ${THEMES[source]}${STATIC ? " s-static" : ""}`}>
      <header className="glass s-head">
        <h1>{TITLES[source]}</h1>
        <div className="s-sources">
          {SOURCES.map(([s, l]) => (
            <button key={s} className={s === source ? "on" : ""} onClick={() => { setSource(s); setTabIdx(0); setRankBy("count"); }}>{l}</button>
          ))}
        </div>
        <div className="s-nav">
          <TrackerPill />
          <button onClick={onWrapped}>Wrapped</button>
          <button onClick={onDashboard}>Dashboard</button>
          <button onClick={onData}>Add data</button>
        </div>
        <div className="s-periods">
          {PERIODS.map(([p, l]) => (
            <button key={p} className={p === period ? "on" : ""} onClick={() => setPeriod(p)}>{l}</button>
          ))}
        </div>
      </header>
      {err && <div className="s-err">{err}</div>}
      {d && tab && (
        <div key={source} className="s-body">
          <section className="s-kpis">
            {d.kpis.map((k, ki) => <Kpi key={`${source}-${period}-${k.label}`} idx={ki} {...k} label={k.label === "Listening time" || k.label === "Screen time" ? `${k.label} · ${d.label}` : k.label} />)}
          </section>

          {d.state !== "ok" && (
            <section className="glass s-banner">
              <b>{d.state === "nothing_imported" ? "Nothing imported yet" : "No data in this period"}</b>
              <span>
                {d.state === "nothing_imported"
                  ? `Nothing has been imported for ${SRC_NAME[d.source]} yet, so every number here is unknown. Unknown is not zero, so none of them is shown as one.`
                  : `Your ${SRC_NAME[d.source]} data covers ${day(d.range.first)} to ${day(d.range.last)}. This period falls outside that range, which is not the same as no activity.`}
              </span>
            </section>
          )}

          {d.coverage && (
            <section className="glass s-banner s-cov">
              <b>Tracker coverage</b>
              <span>
                Recorded something in {fmtN(d.coverage.minutes_covered)} minutes on {d.coverage.days_covered} of {d.coverage.days_in_period} days in this period: {d.coverage.pct}% of the time that has passed. Tracking started on {day(d.coverage.since)}. Time the tracker was off is missing, not zero.
              </span>
              <div className="s-covbar">
                {d.coverage.days.map((x) => (
                  <i
                    key={x.date}
                    className={x.minutes > 0 ? "on" : ""}
                    title={`${x.date}: ${x.minutes} min recorded`}
                    style={{ height: `${x.minutes > 0 ? Math.max(10, Math.min(100, (x.minutes / 1440) * 100)) : 5}%` }}
                  />
                ))}
              </div>
              <span className="s-covnote">{d.coverage.truncated ? "Showing the newest 90 days of this period. " : ""}Each bar is one day; the taller it is, the more of that day the tracker saw.</span>
            </section>
          )}

          <div className="s-grid">
            <section className="glass s-table">
              <div className="s-tabs">
                <div>
                  {d.tabs.map((x, i) => (
                    <button key={x.id} className={i === tabIdx ? "on" : ""} onClick={() => { setTabIdx(i); setRankBy("count"); }}>{x.label}</button>
                  ))}
                </div>
                {both && (
                  <div className="s-rankby">
                    Rank by
                    <button className={rankBy === "count" ? "on" : ""} onClick={() => setRankBy("count")}>{tab.count_label}</button>
                    <button className={rankBy === "weight" ? "on" : ""} onClick={() => setRankBy("weight")}>{vk === "count" ? "Size" : "Time"}</button>
                  </div>
                )}
              </div>
              {rows.length === 0 ? (
                <div className="s-empty">No {source === "screen" ? "tracker samples" : source === "github" ? "commits" : source === "youtube" ? "watch history" : "plays"} in this period.{" "}
                  <div className="s-dbinfo">
                    Database in use: <code>{d.db.path || "unknown"}</code>, {fmtN(d.db.total_rows)} {source === "screen" ? "samples" : source === "github" ? "commits" : source === "youtube" ? "videos" : "plays"} in total.
                    {d.db.total_rows === 0 && " This file has no data for this source. If you expected data, you are probably looking at a different wrapped.db than the one you imported into. Set the right one once in PowerShell: setx WRAPPED_DB \"C:\\full\\path\\wrapped.db\" then reopen the app."}
                  </div>
                  {source === "spotify" && <>Import your export: <code>wrapped spotify import PATH</code></>}
                  {source === "youtube" && <>Import your Takeout: <code>wrapped youtube import PATH</code></>}
                  {source === "github" && <>Sync: <code>wrapped github sync --user NAME</code></>}
                  {source === "screen" && <>Run <code>wrapped track</code> and let it collect.</>}
                </div>
              ) : (
                <table>
                  <thead>
                    <tr><th>#</th><th>{tab.col}</th>
                      {tab.count_label && <th className="r">{tab.count_label}</th>}
                      {tab.weight_kind && <th className="r">{tab.weight_kind === "bytes" ? "Size" : "Time"}</th>}
                    </tr>
                  </thead>
                  <tbody>
                    {rows.map((r, i) => (
                      <tr key={r.name + r.sub} style={{ ["--i" as string]: i }}>
                        <td className="pos">{i + 1}</td>
                        <td>
                          <div className="nm">{r.name}</div>
                          {r.sub && <div className="sb">{r.sub}</div>}
                          <div className="rb"><i style={{ width: `${Math.max(3, (100 * r[by]) / top)}%` }} /></div>
                        </td>
                        {tab.count_label && <td className="r">{fmtN(r.count)}</td>}
                        {tab.weight_kind && <td className="r">{fmtWeight(tab.weight_kind, r.weight)}</td>}
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              <div className="s-foot">{tab.note ?? `Top ${rows.length}, ranked by ${by === "count" ? (tab.count_label ?? "").toLowerCase() : vk === "count" ? "size" : "time"}`}</div>
            </section>

            <aside className="s-side">
              <section className="glass s-panel">
                <h3>By hour <span>busiest at {peak === null ? "-" : hourLabel(peak)}</span></h3>
                <Bars values={d.by_hour} labels={d.by_hour.map((_, h) => hourLabel(h))} accent={peak} fmt={(v) => fmtValue(vk, v)} />
                <div className="s-axis"><span>12 am</span><span>12 pm</span><span>11 pm</span></div>
              </section>
              <section className="glass s-panel">
                <h3>By weekday <span>{valueNoun}</span></h3>
                <Bars values={d.by_weekday} labels={wd} accent={d.by_weekday.some((v) => v > 0) ? d.by_weekday.indexOf(Math.max(...d.by_weekday)) : null} fmt={(v) => fmtValue(vk, v)} />
                <div className="s-axis wk">{wd.map((w) => <span key={w}>{w}</span>)}</div>
              </section>
              <section className="glass s-panel">
                <h3>Last 26 weeks</h3>
                <Heat days={d.heatmap.days} fmt={(v) => fmtValue(vk, v)} />
                <div className="s-foot">{d.heatmap.active_days} of {d.heatmap.total_days} days with activity</div>
              </section>
            </aside>
          </div>

          <section className="glass s-recent">
            <h3>{source === "spotify" ? "Recently played" : source === "youtube" ? "Recently watched" : source === "github" ? "Latest commits" : "Recent apps"}</h3>
            {d.recent.length === 0 ? <div className="s-empty">Nothing yet</div> : (
              <div className="s-rail">
                {d.recent.map((r, i) => (
                  <div key={i} className="s-rc" style={{ ["--i" as string]: i }}><b title={r.title}>{r.title}</b><span>{r.sub || "\u00a0"}</span><em>{ago(r.ts)}</em></div>
                ))}
              </div>
            )}
          </section>

          {o && (
            <section className="glass s-other">
              <h3>The same period elsewhere · {d.label}</h3>
              <div>
                {source !== "spotify" && <span>Spotify <b>{o.spotify_ms > 0 ? durText(o.spotify_ms) : "no data"}</b></span>}
                {source !== "youtube" && <span>YouTube <b>{o.youtube_videos > 0 ? `${o.youtube_videos} videos` : "no data"}</b></span>}
                {source !== "github" && <span>GitHub <b>{o.github_commits > 0 ? `${o.github_commits} commits` : "no data"}</b></span>}
                {source !== "screen" && <span>Screen time <b>{o.screen_secs > 0 ? durText(o.screen_secs * 1000) : "no data"}</b></span>}
              </div>
            </section>
          )}
          <p className="s-note">
            {d.caveats.join(" ")} Not available from this source: {d.unavailable.join(", ")}.
          </p>
        </div>
      )}
    </div>
  );
}
