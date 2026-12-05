import { useEffect, useRef, useState } from "react";
import type { Period, RankRow, Source, Stats, Tab } from "./types";
import TrackerPill from "./Tracker";
import "./stats.css";
import "./fonts/fonts.css";
import "./print.css";

const PERIODS: [Period, string][] = [
  ["today", "Today"], ["week", "This week"], ["month", "This month"], ["lastmonth", "Last month"],
  ["4weeks", "Last 4 weeks"], ["6months", "Last 6 months"], ["year", "This year"], ["all", "All time"],
];
const SOURCES: [Source, string][] = [["spotify", "Spotify"], ["youtube", "YouTube"], ["github", "GitHub"], ["screen", "Screen time"]];
const TITLES: Record<Source, string> = { spotify: "Listening", youtube: "Watching", github: "Committing", screen: "Screen time" };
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
    const t0 = performance.now(), durMs = 900;
    const tick = (t: number) => {
      const k = Math.min(1, (t - t0) / durMs);
      setV(Math.round(to * (1 - Math.pow(1 - k, 3))));
      if (k < 1) raf.current = requestAnimationFrame(tick);
    };
    raf.current = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf.current);
  }, [to]);
  return <>{fmtN(v)}</>;
}

const hashGet = (re: RegExp) => re.exec(location.hash)?.[1];

/* ---------- theme ---------- */
const THEME_KEY = "uw-theme";
type Theme = "dark" | "light";
function readTheme(): Theme {
  const forced = hashGet(/theme=(dark|light)/);
  if (forced === "dark" || forced === "light") return forced;
  try {
    const saved = localStorage.getItem(THEME_KEY);
    if (saved === "dark" || saved === "light") return saved;
  } catch { /* private mode */ }
  return typeof matchMedia !== "undefined" && matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}
// Set before React paints, so the first frame is already on the right paper.
document.documentElement.dataset.theme = readTheme();

/** A ring of dots: the value is how much of the circle is printed solid. */
function DotRing({ pct, value, sub, label }: { pct: number; value: string; sub?: string; label: string }) {
  const N = 60, R = 40, C = 52;
  const dots = [];
  const frac = Math.max(0, Math.min(1, pct));
  for (let k = 0; k < N; k++) {
    const a = -Math.PI / 2 + (2 * Math.PI * k) / N;
    const on = k / N < frac;
    dots.push(
      <circle
        key={k}
        cx={(C + R * Math.cos(a)).toFixed(2)}
        cy={(C + R * Math.sin(a)).toFixed(2)}
        r={on ? 2.7 : 1.2}
        fill={on ? "var(--acc)" : "var(--l3)"}
      />
    );
  }
  return (
    <div className="p-ring">
      <svg width={C * 2} height={C * 2} viewBox={`0 0 ${C * 2} ${C * 2}`} aria-hidden="true">{dots}</svg>
      <div className="rv p-num">{value}{sub && <small style={{ color: "var(--faint)", marginLeft: 4, fontSize: 10 }}>{sub}</small>}</div>
      <div className="rl p-lb p-lb-2">{label}</div>
    </div>
  );
}

export default function StatsView({ onWrapped, onDashboard, onData }: { onWrapped: () => void; onDashboard: () => void; onData: () => void }) {
  const [source, setSource] = useState<Source>(() => (hashGet(/source=(spotify|youtube|github|screen)/) as Source) || "spotify");
  const [period, setPeriod] = useState<Period>(() => (hashGet(/period=(\w+)/) as Period) || "week");
  const [d, setD] = useState<Stats | null>(null);
  const [err, setErr] = useState("");
  const [tabIdx, setTabIdx] = useState(() => Number(hashGet(/tab=(\d)/) ?? 0));
  const [rankBy, setRankBy] = useState<"count" | "weight">("count");
  const [theme, setTheme] = useState<Theme>(readTheme);

  useEffect(() => {
    setErr("");
    fetch(`/api/stats?source=${source}&period=${period}`).then((r) => r.json())
      .then((x) => { if (x.error) throw new Error(x.error); setD(x as Stats); })
      .catch((e: Error) => setErr(`Could not load: ${e.message}`));
  }, [source, period]);

  const flip = () => {
    const next: Theme = theme === "dark" ? "light" : "dark";
    setTheme(next);
    document.documentElement.dataset.theme = next;
    try { localStorage.setItem(THEME_KEY, next); } catch { /* private mode */ }
  };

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
  const topShare = rowSum > 0 ? (rows[0]?.[by] ?? 0) / rowSum : 0;
  const hero = d?.kpis[0];
  const rest = d ? d.kpis.slice(1) : [];

  const tagline = !d || !hero || hero.value === null
    ? "nothing recorded in this period"
    : source === "spotify" ? `${durText(hero.value)} of listening`
    : source === "youtube" ? `${fmtN(hero.value)} videos watched`
    : source === "github" ? `${fmtN(hero.value)} commits pushed`
    : `${durText(hero.value)} at the screen`;

  const recentTitle = source === "spotify" ? "Recently played" : source === "youtube" ? "Recently watched" : source === "github" ? "Latest commits" : "Recent apps";

  return (
    <div className={`p-app${STATIC ? " g-static" : ""}`} data-src={source}>
      <div className="p-top">
        <span className="p-mark">Universal Wrapped</span>
        <nav className="p-nav">
          <button className="on" aria-current="page">Stats</button>
          <button onClick={onDashboard}>Dashboard</button>
          <button onClick={onWrapped}>Wrapped</button>
          <button onClick={onData}>Data</button>
        </nav>
        <div className="p-topright">
          <button className="p-toggle" onClick={flip} aria-label={`Switch to ${theme === "dark" ? "light" : "dark"} mode`}>
            {theme === "dark" ? "Light mode" : "Dark mode"}
          </button>
          <TrackerPill />
        </div>
      </div>

      <div className="p-mast">
        <div>
          <span className="p-lb">Section 01 / {SRC_NAME[source]}</span>
          <h1 className="p-disp">{TITLES[source]}</h1>
          <p className="p-ital">{tagline}</p>
        </div>
        <div>
          <span className="p-lb">Period</span>
          <div className="p-periods">
            {PERIODS.map(([p, l]) => (
              <button key={p} className={p === period ? "on" : ""} onClick={() => setPeriod(p)} aria-pressed={p === period}>{l}</button>
            ))}
          </div>
          <div className="p-sources">
            {SOURCES.map(([s, l]) => (
              <button
                key={s}
                className={`p-src${s === source ? " on" : ""}`}
                style={{ ["--c" as string]: `var(--a-${s})` }}
                onClick={() => { setSource(s); setTabIdx(0); setRankBy("count"); }}
                aria-pressed={s === source}
              >
                <i />{l}
              </button>
            ))}
          </div>
        </div>
      </div>

      {err && <div className="p-note" style={{ margin: "18px 30px 0" }}>{err}</div>}

      {d && (
        <div className="p-cols">
          <div>
            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">02 / The measure</span>
                <span className="p-lb p-lb-2">{d.label}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">
                  {hero && hero.value !== null
                    ? hero.kind === "ms" ? <><Count to={Number(dur(hero.value).big)} /><small style={{ fontSize: "0.34em", fontFamily: '"Space Mono", monospace', letterSpacing: 0 }}>{dur(hero.value).small}</small></>
                    : hero.kind === "hour" ? hourLabel(hero.value)
                    : <Count to={hero.value} />
                    : "-"}
                </b>
                <span>{hero?.label ?? ""}</span>
                <em>{hero?.note ?? ""}</em>
              </div>
              <div>
                {rest.map((k, i) => {
                  const v = k.value === null ? "-"
                    : k.kind === "ms" ? durText(k.value)
                    : k.kind === "hour" ? hourLabel(k.value)
                    : k.kind === "days" ? `${fmtN(k.value)} d`
                    : fmtN(k.value);
                  return (
                    <div className="p-kvrow" key={k.label}>
                      <div className="p-kv">
                        <span className="k">{k.label}</span>
                        <i className="lead" />
                        <span className="v p-num">{v}</span>
                      </div>
                      {k.note && <div className="note">{k.note}</div>}
                    </div>
                  );
                })}
              </div>
              {d.state !== "ok" && (
                <div className="p-note">
                  <b>{d.state === "nothing_imported" ? "Nothing imported yet." : "No data in this period."}</b>{" "}
                  {d.state === "nothing_imported"
                    ? `Nothing has been imported for ${SRC_NAME[d.source]} yet, so every number here is unknown. Unknown is not zero, so none of them is shown as one.`
                    : `Your ${SRC_NAME[d.source]} data covers ${day(d.range.first)} to ${day(d.range.last)}. This period falls outside that range, which is not the same as no activity.`}
                </div>
              )}
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">03 / {tab?.label ?? "Ranked"}</span>
                <span className="p-lb p-lb-2">
                  {d.tabs.map((x, i) => (
                    <button key={x.id} className="p-tab" style={{ marginLeft: 10, color: i === tabIdx ? "var(--ink)" : undefined, borderBottom: i === tabIdx ? "1px solid var(--ink)" : "1px solid transparent", paddingBottom: 2, letterSpacing: "0.14em", fontSize: 9.5 }}
                      onClick={() => { setTabIdx(i); setRankBy("count"); }}>{x.label}</button>
                  ))}
                </span>
              </div>
              {both && (
                <div style={{ display: "flex", gap: 12, marginBottom: 8, alignItems: "baseline" }}>
                  <span className="p-lb p-lb-2">Rank by</span>
                  <button className="p-tab" onClick={() => setRankBy("count")} style={{ color: rankBy === "count" ? "var(--ink)" : undefined, borderBottom: rankBy === "count" ? "1px solid var(--ink)" : "1px solid transparent", paddingBottom: 2, letterSpacing: "0.14em", fontSize: 9.5 }}>{tab?.count_label}</button>
                  <button className="p-tab" onClick={() => setRankBy("weight")} style={{ color: rankBy === "weight" ? "var(--ink)" : undefined, borderBottom: rankBy === "weight" ? "1px solid var(--ink)" : "1px solid transparent", paddingBottom: 2, letterSpacing: "0.14em", fontSize: 9.5 }}>{vk === "count" ? "size" : "time"}</button>
                </div>
              )}
              {rows.length === 0 ? (
                <div className="p-empty">
                  No {source === "screen" ? "tracker samples" : source === "github" ? "commits" : source === "youtube" ? "watch history" : "plays"} in this period.
                  <div style={{ marginTop: 6, color: "var(--faint)" }}>
                    Database in use: <code>{d.db.path || "unknown"}</code>, {fmtN(d.db.total_rows)} {source === "screen" ? "samples" : source === "github" ? "commits" : source === "youtube" ? "videos" : "plays"} in total.
                    {d.db.total_rows === 0 && " This file has no data for this source. If you expected data, you are probably looking at a different wrapped.db than the one you imported into. Set the right one once in PowerShell: setx WRAPPED_DB \"C:\\\\full\\\\path\\\\wrapped.db\" then reopen the app."}
                  </div>
                  {source === "spotify" && <div style={{ marginTop: 6 }}>Import your export: <code>wrapped spotify import PATH</code></div>}
                  {source === "youtube" && <div style={{ marginTop: 6 }}>Import your Takeout: <code>wrapped youtube import PATH</code></div>}
                  {source === "github" && <div style={{ marginTop: 6 }}>Sync: <code>wrapped github sync --user NAME</code></div>}
                  {source === "screen" && <div style={{ marginTop: 6 }}>Run <code>wrapped track</code> and let it collect.</div>}
                </div>
              ) : (
                <table className="p-tbl">
                  <tbody>
                    {rows.map((r, i) => {
                      const share = Math.max(2, Math.round((100 * r[by]) / top));
                      const dot = 0.7 + (share / 100) * 1.5;
                      return (
                        <tr key={r.name + r.sub} className="p-anim" style={{ ["--i" as string]: i }}>
                          <td className="pos">{String(i + 1).padStart(2, "0")}</td>
                          <td>
                            <div className="nm">{r.name}{r.sub && <span>{r.sub}</span>}</div>
                            <div className="p-htbar"><i className="ht" style={{ width: `${share}%`, ["--r" as string]: `${dot.toFixed(2)}px` }} /></div>
                          </td>
                          {tab?.count_label && <td className="v p-num">{fmtN(r.count)}</td>}
                          {tab?.weight_kind && <td className="v p-num">{fmtWeight(tab.weight_kind, r.weight)}</td>}
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              )}
              <div className="p-lb p-lb-2" style={{ marginTop: 10, letterSpacing: "0.12em" }}>
                {tab?.note ?? `Top ${rows.length}, ranked by ${by === "count" ? (tab?.count_label ?? "").toLowerCase() : vk === "count" ? "size" : "time"}`}
              </div>
            </section>

          </div>

          <div>
            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">04 / The rhythm</span>
                <span className="p-lb p-lb-2">peak {peak === null ? "none" : hourLabel(peak)}</span>
              </div>
              <div className="p-chart">
                {d.by_hour.map((v, i) => {
                  const pct = v / Math.max(...d.by_hour, 1);
                  return (
                    <span key={i} title={`${hourLabel(i)}: ${v ? fmtValue(vk, v) : "nothing"}`}>
                      <i className="ht p-print" style={{ height: `${Math.max(2, pct * 100)}%`, ["--r" as string]: `${(0.7 + 1.4 * pct).toFixed(2)}px`, ["--i" as string]: i }} />
                    </span>
                  );
                })}
              </div>
              <div className="p-axis">
                <span className="p-lb p-lb-2">00</span><span className="p-lb p-lb-2">06</span><span className="p-lb p-lb-2">12</span><span className="p-lb p-lb-2">18</span><span className="p-lb p-lb-2">23</span>
              </div>
              <div className="p-wk" style={{ marginTop: 18 }}>
                {d.by_weekday.map((v, i) => {
                  const pct = v / Math.max(...d.by_weekday, 1);
                  return (
                    <div key={i} title={`${wd[i]}: ${v ? fmtValue(vk, v) : "nothing"}`}>
                      <i className="ht p-print" style={{ height: `${Math.max(4, pct * 100)}%`, ["--r" as string]: `${(0.7 + 1.4 * pct).toFixed(2)}px`, ["--i" as string]: i + 24, opacity: i === wdPeak ? 1 : 0.8 }} />
                      <span className="p-lb p-lb-2">{wd[i].slice(0, 2)}</span>
                    </div>
                  );
                })}
              </div>
            </section>


            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">05 / The gauges</span>
                <span className="p-lb p-lb-2">{d.label}</span>
              </div>
              <div className="p-rings">
                {d.coverage && <DotRing pct={d.coverage.pct / 100} value={`${d.coverage.pct}%`} sub="seen" label="coverage" />}
                <DotRing pct={d.heatmap.total_days ? d.heatmap.active_days / d.heatmap.total_days : 0} value={fmtN(d.heatmap.active_days)} sub={`/${d.heatmap.total_days}`} label="days active" />
                <DotRing pct={peak === null ? 0 : (peak + 1) / 24} value={peak === null ? "-" : hourMono(peak)} label="peak hour" />
                <DotRing pct={topShare} value={`${Math.round(topShare * 100)}%`} sub="top" label="top share" />
              </div>
            </section>

            {d.coverage && (
              <section className="p-sec">
                <div className="p-sechead">
                  <span className="p-lb">06 / Tracker coverage</span>
                  <span className="p-lb p-lb-2">{d.coverage.days_covered}/{d.coverage.days_in_period} days</span>
                </div>
                <div className="p-cov">
                  {d.coverage.days.map((x) => (
                    <i
                      key={x.date}
                      className="ht"
                      title={`${x.date}: ${x.minutes} min recorded`}
                      style={{ height: `${x.minutes > 0 ? Math.max(12, Math.min(100, (x.minutes / 1440) * 100)) : 4}%`, ["--r" as string]: x.minutes > 0 ? "1.1px" : "0.6px", opacity: x.minutes > 0 ? 1 : 0.4 }}
                    />
                  ))}
                </div>
                <p style={{ margin: 0, fontSize: 11.5, color: "var(--faint)", lineHeight: 1.5 }}>
                  Recorded something in {fmtN(d.coverage.minutes_covered)} minutes on {d.coverage.days_covered} of {d.coverage.days_in_period} days in this period: {d.coverage.pct}% of the time that has passed. Tracking started on {day(d.coverage.since)}. Time the tracker was off is missing, not zero.{d.coverage.truncated ? " Showing the newest 90 days of this period." : ""}
                </p>
              </section>
            )}

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">07 / {recentTitle}</span>
                <span className="p-lb p-lb-2">{d.recent.length} items</span>
              </div>
              {d.recent.length === 0 ? <div className="p-empty">Nothing yet.</div> : (
                <div className="p-recent">
                  {d.recent.map((r, i) => (
                    <div className="p-rc" key={i}>
                      <b title={r.title}>{r.title}</b>
                      <i className="lead" />
                      <em>{r.sub ? `${r.sub} · ` : ""}{ago(r.ts)}</em>
                    </div>
                  ))}
                </div>
              )}
            </section>
          </div>
        </div>
      )}

        {d && (
          <section className="p-sec p-wide">
                  <div className="p-sechead">
                    <span className="p-lb">08 / The year</span>
                    <span className="p-lb p-lb-2">{d.heatmap.active_days}/{d.heatmap.total_days} days</span>
                  </div>
                  <div className="p-year">
                  <div className="p-dots">
                    {d.heatmap.days.map((x, i) => {
                      const max = Math.max(...d.heatmap.days.map((y) => y.v), 1);
                      const k = x.v === 0 ? 0 : Math.min(1, x.v / max);
                      return (
                        <i
                          key={x.date}
                          className="p-print"
                          title={`${x.date}: ${x.v ? fmtValue(vk, x.v) : "nothing"}`}
                          style={{ ["--r" as string]: `${(0.85 + 1.1 * k).toFixed(2)}px`, ["--o" as string]: `${x.v === 0 ? 0.45 : 0.6 + 0.4 * k}`, ["--i" as string]: Math.floor(i / 7) }}
                        />
                      );
                    })}
                  </div>
                  <p style={{ margin: 0, maxWidth: 260, fontSize: 11.5, lineHeight: 1.5, color: "var(--faint)" }}>
                    26 weeks, one square a day, Monday first. Inside each square the dots print denser the more that day holds; an empty day keeps a single faint screen. <b style={{ color: "var(--ink-2)", fontWeight: 500 }}>{d.heatmap.active_days}</b> of {d.heatmap.total_days} days carry data.
                  </p>
                  </div>
                </section>
      )}

      {d && (
        <div className="p-foot">
          <p><span className="p-lb">Source</span>{SRC_NAME[d.source]} · {d.label}</p>
          <p><span className="p-lb">State</span>{d.state === "ok" ? "data in range" : d.state === "nothing_imported" ? "nothing imported" : "outside range"}</p>
          <p><span className="p-lb">Rows in database</span>{fmtN(d.db.total_rows)} in <code className="p-mono">{d.db.path ? d.db.path.split(/[\\/]/).pop() : "unknown file"}</code></p>
          <p><span className="p-lb">Peak hour</span>{peak === null ? "no data" : `${hourMono(peak)} · ${fmtValue(vk, d.by_hour[peak])}`}</p>
          <p><span className="p-lb">Busiest day</span>{wdPeak === null ? "no data" : `${wd[wdPeak]} · ${fmtValue(vk, d.by_weekday[wdPeak])}`}</p>
          <p><span className="p-lb">Top item</span>{rows.length ? rows[0].name : "none"}</p>
          <p><span className="p-lb">Elsewhere</span>{o ? `${o.youtube_videos} YouTube · ${o.github_commits} GitHub` : "-"}{o ? ` · ${durText(o.spotify_ms)} Spotify · ${durText(o.screen_secs * 1000)} screen` : ""}</p>
          <p><span className="p-lb">Caveats</span>{d.caveats.join(" ")}</p>
          <p><span className="p-lb">Not available from this source</span>{d.unavailable.join(", ")}.</p>
        </div>
      )}

      <div className="p-wordmark" aria-hidden="true">Universal Wrapped</div>
    </div>
  );
}
