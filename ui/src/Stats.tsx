import { useEffect, useRef, useState } from "react";
import type { Period, RankRow, Source, Stats, Tab } from "./types";
import TrackerPill from "./Tracker";
import "./stats.css";

const PERIODS: [Period, string][] = [
  ["today", "Today"], ["week", "This week"], ["month", "This month"], ["lastmonth", "Last month"],
  ["4weeks", "Last 4 weeks"], ["6months", "Last 6 months"], ["year", "This year"], ["all", "All time"],
];
const SOURCES: [Source, string][] = [["spotify", "Spotify"], ["youtube", "YouTube"], ["github", "GitHub"], ["screen", "Screen time"]];
const ABBR: Record<Source, string> = { spotify: "SPO", youtube: "YT", github: "GH", screen: "SCR" };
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
const hourMono = (h: number) => `${String(h).padStart(2, "0")}:00`;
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
    else { big = <Count to={value} />; small = kind === "days" ? "d" : ""; }
  }
  return (
    <div className="g-panel g-kpi" style={{ ["--i" as string]: idx }}>
      <span className="g-kpi-lb">{label}</span>
      <div className="g-kpi-val g-num g-glow">{big}<span>{small}</span></div>
      <div className="g-kpi-note">{note ?? "\u00a0"}</div>
    </div>
  );
}

/** A ring gauge. `pct` is 0..1 and always has a real denominator. */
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

/** 24-hour spark line with the peak hour marked by a floating readout chip. */
function Spark({ values, fmt, peak }: { values: number[]; fmt: (v: number) => string; peak: number | null }) {
  const w = 320, h = 92, pad = 8;
  const max = Math.max(...values, 1);
  const x = (i: number) => (values.length > 1 ? (i / (values.length - 1)) * w : 0);
  const y = (v: number) => h - pad - (v / max) * (h - pad * 2);
  const line = values.map((v, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(v).toFixed(1)}`).join(" ");
  const area = `${line} L${w} ${h} L0 ${h} Z`;
  const px = peak === null ? 0 : x(peak);
  const py = peak === null ? 0 : y(values[peak] ?? 0);
  return (
    <div className="g-sparkwrap">
      {peak !== null && (
        <div className="g-tip" style={{ left: `${Math.min(88, Math.max(12, (px / w) * 100))}%`, top: `${Math.min(88, Math.max(22, (py / h) * 100 - 4))}%` }}>
          <i />
          {hourMono(peak)} · {fmt(values[peak])}
        </div>
      )}
      <svg className="g-spark" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" aria-hidden="true">
        <defs>
          <linearGradient id="sparkfill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="var(--g-accent)" stopOpacity="0.34" />
            <stop offset="100%" stopColor="var(--g-accent)" stopOpacity="0" />
          </linearGradient>
        </defs>
        <path d={area} fill="url(#sparkfill)" />
        <path className="g-spark-glow" d={line} />
        <path className="g-spark-line" d={line} />
        {peak !== null && (
          <>
            <circle className="g-spark-dot-halo" cx={px} cy={py} r="7" />
            <circle className="g-spark-dot" cx={px} cy={py} r="2.6" />
          </>
        )}
      </svg>
      <div className="g-axis"><span>00</span><span>06</span><span>12</span><span>18</span><span>23</span></div>
    </div>
  );
}

function Heat({ days, fmt }: { days: { date: string; v: number }[]; fmt: (v: number) => string }) {
  const max = Math.max(...days.map((x) => x.v), 1);
  return (
    <div className="g-heat">
      {days.map((x) => {
        const lvl = x.v === 0 ? 0 : Math.min(4, 1 + Math.floor((3.999 * x.v) / max));
        return <i key={x.date} className={`l${lvl}`} title={`${x.date}: ${x.v ? fmt(x.v) : "nothing"}`} />;
      })}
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
  const rowSum = rows.reduce((n, r) => n + (r[by] || 0), 0);
  const wd = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const peak = d && d.by_hour.some((v) => v > 0) ? d.by_hour.indexOf(Math.max(...d.by_hour)) : null;
  const wdPeak = d && d.by_weekday.some((v) => v > 0) ? d.by_weekday.indexOf(Math.max(...d.by_weekday)) : null;
  const o = d?.other;
  const vk = d?.value_kind ?? "count";
  const valueNoun = vk === "count" ? (source === "github" ? "commits" : "videos") : "time";
  const otherMax = o ? Math.max(o.spotify_ms / 60000, o.youtube_videos, o.github_commits, o.screen_secs / 60, 1) : 1;
  const railBar: Record<Source, number> = o
    ? {
        spotify: (o.spotify_ms / 60000) / otherMax,
        youtube: o.youtube_videos / otherMax,
        github: o.github_commits / otherMax,
        screen: (o.screen_secs / 60) / otherMax,
      }
    : { spotify: 0, youtube: 0, github: 0, screen: 0 };
  const topShare = rowSum > 0 ? (rows[0]?.[by] ?? 0) / rowSum : 0;

  return (
    <div className={`g-app ${THEMES[source]}${STATIC ? " g-static" : ""}`}>
      <aside className="g-rail">
        <div className="g-logo">UW</div>
        <nav className="g-src">
          {SOURCES.map(([s, l]) => (
            <button
              key={s}
              className={s === source ? "on" : ""}
              onClick={() => { setSource(s); setTabIdx(0); setRankBy("count"); }}
              title={l}
            >
              <span className="g-abbr">{ABBR[s]}</span>
              <span className="g-src-bar"><i style={{ width: `${Math.max(6, Math.round((railBar[s] || 0) * 100))}%` }} /></span>
            </button>
          ))}
        </nav>
        <div className="g-rail-foot">
          <button onClick={onWrapped}>Wrap</button>
          <button onClick={onDashboard}>Dash</button>
          <button onClick={onData}>Data</button>
        </div>
      </aside>

      <main className="g-main">
        <header className="g-bar">
          <h1>{TITLES[source]}</h1>
          <span className="g-sub">{d ? d.label : "loading"}</span>
          <div className="g-chips">
            {PERIODS.map(([p, l]) => (
              <button key={p} className={`g-chip${p === period ? " on" : ""}`} onClick={() => setPeriod(p)}>{l}</button>
            ))}
          </div>
          <div className="g-bar-right"><TrackerPill /></div>
        </header>

        {err && <div className="g-panel g-err">{err}</div>}

        {d && tab && (
          <>
            <section className="g-kpis">
              {d.kpis.map((k, ki) => (
                <Kpi
                  key={`${source}-${period}-${k.label}`}
                  idx={ki}
                  {...k}
                  label={k.label === "Listening time" || k.label === "Screen time" ? `${k.label}` : k.label}
                />
              ))}
            </section>

            {d.state !== "ok" && (
              <section className="g-panel g-banner">
                <b>{d.state === "nothing_imported" ? "Nothing imported yet" : "No data in this period"}</b>
                <span>
                  {d.state === "nothing_imported"
                    ? `Nothing has been imported for ${SRC_NAME[d.source]} yet, so every number here is unknown. Unknown is not zero, so none of them is shown as one.`
                    : `Your ${SRC_NAME[d.source]} data covers ${day(d.range.first)} to ${day(d.range.last)}. This period falls outside that range, which is not the same as no activity.`}
                </span>
              </section>
            )}

            {d.coverage && (
              <section className="g-panel g-banner">
                <b>Tracker coverage</b>
                <span>
                  Recorded something in {fmtN(d.coverage.minutes_covered)} minutes on {d.coverage.days_covered} of {d.coverage.days_in_period} days in this period: {d.coverage.pct}% of the time that has passed. Tracking started on {day(d.coverage.since)}. Time the tracker was off is missing, not zero.
                </span>
                <div className="g-covbar">
                  {d.coverage.days.map((x) => (
                    <i
                      key={x.date}
                      className={x.minutes > 0 ? "on" : ""}
                      title={`${x.date}: ${x.minutes} min recorded`}
                      style={{ height: `${x.minutes > 0 ? Math.max(10, Math.min(100, (x.minutes / 1440) * 100)) : 5}%` }}
                    />
                  ))}
                </div>
                <span className="g-status-sub">
                  {d.coverage.truncated ? "Showing the newest 90 days of this period. " : ""}Each bar is one day; the taller it is, the more of that day the tracker saw.
                </span>
              </section>
            )}

            <div className="g-cols">
              <div className="g-side">
              <section className="g-panel">
                <div className="g-head">
                  <h3>{tab.label}</h3>
                  <span>{d.label}</span>
                </div>
                <div className="g-tabs">
                  {d.tabs.map((x, i) => (
                    <button key={x.id} className={`g-chip${i === tabIdx ? " on" : ""}`} onClick={() => { setTabIdx(i); setRankBy("count"); }}>{x.label}</button>
                  ))}
                  <span className="g-spacer" />
                  {both && (
                    <>
                      <span className="g-lb" style={{ marginRight: 4 }}>rank by</span>
                      <button className={`g-chip${rankBy === "count" ? " on" : ""}`} onClick={() => setRankBy("count")}>{tab.count_label}</button>
                      <button className={`g-chip${rankBy === "weight" ? " on" : ""}`} onClick={() => setRankBy("weight")}>{vk === "count" ? "size" : "time"}</button>
                    </>
                  )}
                </div>
                {rows.length === 0 ? (
                  <div className="g-empty">
                    No {source === "screen" ? "tracker samples" : source === "github" ? "commits" : source === "youtube" ? "watch history" : "plays"} in this period.
                    <div className="g-status-sub" style={{ marginTop: 8, whiteSpace: "normal" }}>
                      Database in use: <code>{d.db.path || "unknown"}</code>, {fmtN(d.db.total_rows)} {source === "screen" ? "samples" : source === "github" ? "commits" : source === "youtube" ? "videos" : "plays"} in total.
                      {d.db.total_rows === 0 && " This file has no data for this source. If you expected data, you are probably looking at a different wrapped.db than the one you imported into. Set the right one once in PowerShell: setx WRAPPED_DB \"C:\\\\full\\\\path\\\\wrapped.db\" then reopen the app."}
                    </div>
                    {source === "spotify" && <div style={{ marginTop: 8 }}>Import your export: <code>wrapped spotify import PATH</code></div>}
                    {source === "youtube" && <div style={{ marginTop: 8 }}>Import your Takeout: <code>wrapped youtube import PATH</code></div>}
                    {source === "github" && <div style={{ marginTop: 8 }}>Sync: <code>wrapped github sync --user NAME</code></div>}
                    {source === "screen" && <div style={{ marginTop: 8 }}>Run <code>wrapped track</code> and let it collect.</div>}
                  </div>
                ) : (
                  <table className="g-tbl">
                    <thead>
                      <tr>
                        <th>#</th>
                        <th>{tab.col}</th>
                        {tab.count_label && <th className="r">{tab.count_label}</th>}
                        {tab.weight_kind && <th className="r">{tab.weight_kind === "bytes" ? "size" : "time"}</th>}
                      </tr>
                    </thead>
                    <tbody>
                      {rows.map((r, i) => (
                        <tr key={r.name + r.sub}>
                          <td className="pos">{String(i + 1).padStart(2, "0")}</td>
                          <td>
                            <div className="nm">{r.name}{r.sub && <span className="sb">{r.sub}</span>}</div>
                            <div className="g-rowbar"><i style={{ width: `${Math.max(2, (100 * r[by]) / top)}%` }} /></div>
                          </td>
                          {tab.count_label && <td className="r"><span className="val">{fmtN(r.count)}</span></td>}
                          {tab.weight_kind && <td className="r"><span className="val">{fmtWeight(tab.weight_kind, r.weight)}</span></td>}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
                <div className="g-note" style={{ marginTop: 10 }}>
                  {tab.note ?? `Top ${rows.length}, ranked by ${by === "count" ? (tab.count_label ?? "").toLowerCase() : vk === "count" ? "size" : "time"}`}
                </div>
              </section>

              <section className="g-panel">
              <div className="g-head">
                <h3>{source === "spotify" ? "Recently played" : source === "youtube" ? "Recently watched" : source === "github" ? "Latest commits" : "Recent apps"}</h3>
                <span>{d.recent.length} items</span>
              </div>
              {d.recent.length === 0 ? <div className="g-empty">Nothing yet</div> : (
                <div className="g-rail-list">
                  {d.recent.map((r, i) => (
                    <div key={i} className="g-rc"><b title={r.title}>{r.title}</b><span>{r.sub || "\u00a0"}</span><em>{ago(r.ts)}</em></div>
                  ))}
                </div>
              )}
              </section>

              </div>

              <div className="g-side">
                <section className="g-panel">
                  <div className="g-head"><h3>Gauges</h3><span>{d.label}</span></div>
                  <div className="g-gauges">
                    {d.coverage && <Ring pct={d.coverage.pct / 100} value={`${d.coverage.pct}%`} sub="seen" label="coverage" warn={d.coverage.pct < 60} />}
                    <Ring pct={d.heatmap.total_days ? d.heatmap.active_days / d.heatmap.total_days : 0} value={fmtN(d.heatmap.active_days)} sub={`/${d.heatmap.total_days}`} label="days active" />
                    <Ring pct={peak === null ? 0 : (peak + 1) / 24} value={peak === null ? "-" : hourMono(peak)} label="peak hour" />
                    <Ring pct={topShare} value={`${Math.round(topShare * 100)}%`} sub="top" label="top share" />
                  </div>
                </section>

                <section className="g-panel">
                  <div className="g-head"><h3>By hour</h3><span>peak {peak === null ? "-" : hourLabel(peak)}</span></div>
                  <Spark values={d.by_hour} fmt={(v) => fmtValue(vk, v)} peak={peak} />
                </section>

                <section className="g-panel">
                  <div className="g-head"><h3>By weekday</h3><span>{valueNoun}</span></div>
                  <div className="g-wk">
                    {d.by_weekday.map((v, i) => (
                      <div key={i} title={`${wd[i]}: ${fmtValue(vk, v)}`}>
                        <i className={i === wdPeak ? "hot" : ""} style={{ height: `${Math.max(3, (100 * v) / Math.max(...d.by_weekday, 1))}%` }} />
                        <span>{wd[i].slice(0, 2)}</span>
                      </div>
                    ))}
                  </div>
                </section>

                <section className="g-panel">
                  <div className="g-head"><h3>Last 26 weeks</h3><span>{d.heatmap.active_days}/{d.heatmap.total_days} days</span></div>
                  <Heat days={d.heatmap.days} fmt={(v) => fmtValue(vk, v)} />
                </section>
              </div>
            </div>

            <section className="g-status">
              <Cell label="source" value={SRC_NAME[source]} sub={d.label} />
              <Cell label="state" value={d.state === "ok" ? "data in range" : d.state === "nothing_imported" ? "nothing imported" : "outside range"} tone={d.state === "ok" ? "ok" : "warn"} />
              <Cell label="rows in db" value={fmtN(d.db.total_rows)} sub={d.db.path ? d.db.path.split(/[\\/]/).pop() : "unknown file"} mono />
              <Cell label="coverage" value={d.coverage ? `${d.coverage.pct}%` : "n/a"} sub={d.coverage ? `${d.coverage.days_covered}/${d.coverage.days_in_period} days seen` : "no tracker data"} tone={d.coverage && d.coverage.pct < 60 ? "warn" : "ok"} />
              <Cell label="peak hour" value={peak === null ? "no data" : hourMono(peak)} sub={peak === null ? "" : fmtValue(vk, d.by_hour[peak])} tone={peak === null ? "warn" : "ok"} />
              <Cell label="busiest day" value={wdPeak === null ? "no data" : wd[wdPeak]} sub={wdPeak === null ? "" : fmtValue(vk, d.by_weekday[wdPeak])} tone={wdPeak === null ? "warn" : "ok"} />
              <Cell label="top item" value={rows.length ? rows[0].name : "none"} sub={rows.length ? (tab?.col ?? "").toLowerCase() : "nothing in period"} mono />
              <Cell label="recent" value={`${d.recent.length} items`} sub={d.recent.length ? `newest ${ago(d.recent[0].ts)}` : "nothing yet"} />
              <Cell label="elsewhere" value={o ? `${o.youtube_videos} yt · ${o.github_commits} gh` : "-"} sub={o ? `${durText(o.spotify_ms)} spotify · ${durText(o.screen_secs * 1000)} screen` : ""} mono />
              <Cell label="not available" value={`${d.unavailable.length} fields`} sub={d.unavailable.slice(0, 2).join(", ")} tone="warn" />
            </section>

            <p className="g-note">
              {d.caveats.join(" ")} <b>Not available from this source:</b> {d.unavailable.join(", ")}.
            </p>
          </>
        )}
      </main>
    </div>
  );
}
