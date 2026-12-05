import { useEffect, useRef, useState } from "react";
import type { Period, RankRow, Source, Stats, Tab } from "./types";
import { Paper, STATIC, Wordmark, dur, durText, fmtN } from "./Print";
import { counted, label, locale, t, tf, type Key } from "./i18n";
import { getSetting, setSetting } from "./settings";

const PERIODS: [Period, string][] = [
  ["today", "Today"], ["week", "This week"], ["month", "This month"], ["lastmonth", "Last month"],
  ["4weeks", "Last 4 weeks"], ["6months", "Last 6 months"], ["year", "This year"], ["all", "All time"],
];
const SOURCES: [Source, string][] = [["spotify", "Spotify"], ["youtube", "YouTube"], ["github", "GitHub"], ["screen", "Screen time"], ["other", "Other media"]];
const NO_ROWS: Record<Source, Key> = { spotify: "stat.noRowsSpotify", youtube: "stat.noRowsYoutube", github: "stat.noRowsGithub", screen: "stat.noRowsScreen", other: "stat.noRowsOther" };
const TITLES: Record<Source, string> = { spotify: "Listening", youtube: "Watching", github: "Committing", screen: "Screen time", other: "Playing" };
const SRC_NAME: Record<Source, string> = { spotify: "Spotify", youtube: "YouTube", github: "GitHub", screen: "screen time", other: "Other media" };
const day = (s: string | null | undefined) => (s ? s.slice(0, 10) : "?");

/* A person says 3 الفجر and 8 بالليل, not 03:00 and 20:00. */
const hourLabel = (h: number) => {
  if (locale() === "ar") {
    const n = h % 12 === 0 ? 12 : h % 12;
    const part = h === 0 || h >= 19 ? "بالليل" : h < 5 ? "الفجر" : h < 12 ? "الصبح" : h < 16 ? "الضهر" : "العصر";
    return `${n} ${part}`;
  }
  return h === 0 ? "12 am" : h < 12 ? `${h} am` : h === 12 ? "12 pm" : `${h - 12} pm`;
};
const hourMono = (h: number) => `${String(h).padStart(2, "0")}:00`;
/* The Elsewhere line is brand names and numerals, so it stays Latin and left to right: an Arabic
   duration wedged between two Latin names is where the bidi engine starts reordering words. */
const compact = (ms: number) => { const m = Math.round(ms / 60000), h = Math.floor(m / 60); return h > 0 ? `${h}h ${String(m % 60).padStart(2, "0")}m` : `${m}m`; };

/* Two of the notes the backend writes carry a date inside them, so they are matched rather than
   looked up: the words around the dates have to be Arabic, the dates stay as they are. */
const noteText = (s: string): string => {
  if (locale() !== "ar") return s;
  if (s === "nothing imported for this source yet") return "لسه مفيش حاجة اتحمّلت من المصدر ده";
  const m = /^no data in this period; the data covers (\S+) to (\S+)$/.exec(s);
  if (m) return `مفيش بيانات في الفترة دي؛ البيانات عندك من ${m[1]} لـ${m[2]}`;
  return label(s);
};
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
  if (locale() === "ar") {
    // من ساعتين and من 3 أيام: the noun follows the count, the way a person says it.
    if (s < 3600) { const m = Math.max(1, Math.round(s / 60)); return m === 1 ? "من دقيقة" : m === 2 ? "من دقيقتين" : `من ${m} دقايق`; }
    if (s < 86400) { const h = Math.round(s / 3600); return h === 1 ? "من ساعة" : h === 2 ? "من ساعتين" : `من ${h} ساعات`; }
    const d = Math.round(s / 86400); return d === 1 ? "من يوم" : d === 2 ? "من يومين" : `من ${d} أيام`;
  }
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} hr ago`;
  return `${Math.round(s / 86400)} d ago`;
}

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

export default function StatsView({ go }: { go: (v: "stats" | "dashboard" | "wrapped" | "data") => void }) {
  const [source, setSourceOnly] = useState<Source>(
    () => (hashGet(/source=(spotify|youtube|github|screen|other)/) as Source) || (getSetting("ui.stats.source", "spotify") as Source)
  );
  const [period, setPeriodOnly] = useState<Period>(
    () => (hashGet(/period=(\w+)/) as Period) || (getSetting("ui.stats.period", "week") as Period)
  );
  const [d, setD] = useState<Stats | null>(null);
  const [err, setErr] = useState("");
  const [tabIdx, setTabIdxOnly] = useState(() => Number(hashGet(/tab=(\d)/) ?? getSetting("ui.stats.tab", "0")));
  const [rankBy, setRankByOnly] = useState<"count" | "weight">(
    () => (getSetting("ui.stats.rank", "count") === "weight" ? "weight" : "count")
  );

  /* Kept in the database, so the same tab is open tomorrow and the CLI agrees with the page. */
  const setSource = (s: Source) => { setSourceOnly(s); setSetting("ui.stats.source", s); };
  const setPeriod = (p: Period) => { setPeriodOnly(p); setSetting("ui.stats.period", p); };
  const setTabIdx = (i: number) => { setTabIdxOnly(i); setSetting("ui.stats.tab", String(i)); };
  const setRankBy = (r: "count" | "weight") => { setRankByOnly(r); setSetting("ui.stats.rank", r); };

  /* The page used to read once on open and then hold a stale number: a video the tracker captured a
     minute ago still read as zero, which turns a working capture into a bug report. It now reads
     again when the window comes back to the front or the tab becomes visible, and on a slow poll
     while it is on screen, so a page left open on a second monitor still fills in. The query is a
     local SQLite read, so the poll costs nothing worth counting. */
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (STATIC) return;
    const bump = () => setTick((n) => n + 1);
    const onVis = () => { if (!document.hidden) bump(); };
    const id = window.setInterval(() => { if (!document.hidden) bump(); }, 15_000);
    window.addEventListener("focus", bump);
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.clearInterval(id);
      window.removeEventListener("focus", bump);
      document.removeEventListener("visibilitychange", onVis);
    };
  }, []);

  useEffect(() => {
    setErr("");
    fetch(`/api/stats?source=${source}&period=${period}`).then((r) => r.json())
      .then((x) => { if (x.error) throw new Error(x.error); setD(x as Stats); })
      .catch((e: Error) => setErr(tf("stat.loadFailed", { e: e.message })));
  }, [source, period, tick]);

  const tab: Tab | undefined = d ? d.tabs[Math.min(tabIdx, d.tabs.length - 1)] : undefined;
  const both = !!tab && tab.count_label !== null && tab.weight_kind !== null;
  const by: "count" | "weight" = !tab ? "count" : tab.count_label === null ? "weight" : tab.weight_kind === null ? "count" : rankBy;
  const rows: RankRow[] = tab ? [...tab.rows].sort((a, b) => b[by] - a[by] || b.count - a.count || b.weight - a.weight).slice(0, 10) : [];
  const top = rows.length ? rows[0][by] || 1 : 1;
  const rowSum = rows.reduce((n, r) => n + (r[by] || 0), 0);
  const wd = locale() === "ar"
    ? ["الاتنين", "التلات", "الأربع", "الخميس", "الجمعة", "السبت", "الحد"]
    : ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const wdShort = locale() === "ar" ? ["تن", "تل", "أر", "خم", "جم", "سب", "حد"] : null;
  const peak = d && d.by_hour.some((v) => v > 0) ? d.by_hour.indexOf(Math.max(...d.by_hour)) : null;
  const wdPeak = d && d.by_weekday.some((v) => v > 0) ? d.by_weekday.indexOf(Math.max(...d.by_weekday)) : null;
  const o = d?.other;
  const vk = d?.value_kind ?? "count";
  const topShare = rowSum > 0 ? (rows[0]?.[by] ?? 0) / rowSum : 0;
  const hero = d?.kpis[0];
  const rest = d ? d.kpis.slice(1) : [];

  const tagline = !d || !hero || hero.value === null
    ? t("stat.nothingRecorded")
    : source === "spotify" ? tf("stat.ofListening", { dur: durText(hero.value) })
    : source === "youtube" ? counted(hero.value, ["video", "videos"], ["فيديو واحد", "فيديوهين", "فيديوهات", "فيديو"])
    : source === "github" ? counted(hero.value, ["commit", "commits"], ["كوميت واحد", "كوميتين", "كوميتات", "كوميت"])
    : source === "other" ? tf("stat.ofPlayback", { dur: durText(hero.value) })
    : tf("stat.atScreen", { dur: durText(hero.value) });

  const recentTitle = t(`stat.recent.${source}` as Key);

  return (
    <Paper view="stats" go={go} src={source}>
      <div className="p-mast">
        <div>
          <span className="p-lb">Page 01 / {label(SRC_NAME[source])}</span>
          <h1 className="p-disp">{t(`title.${source}` as Key)}</h1>
          <p className="p-ital">{tagline}</p>
        </div>
        <div>
          <span className="p-lb">{t("label.period")}</span>
          <div className="p-periods">
            {PERIODS.map(([p, l]) => (
              <button key={p} className={p === period ? "on" : ""} onClick={() => setPeriod(p)} aria-pressed={p === period}>{label(l)}</button>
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
                <i />{label(l)}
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
                <span className="p-lb">{t("stat.measure")}</span>
                <span className="p-lb p-lb-2">{label(d.label)}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">
                  {hero && hero.value !== null
                    ? hero.kind === "ms" ? <><Count to={Number(dur(hero.value).big)} /><small style={{ fontSize: "0.34em", fontFamily: '"Space Mono", "UW Arabic Text", monospace', letterSpacing: 0 }}>{dur(hero.value).small}</small></>
                    : hero.kind === "hour" ? hourLabel(hero.value)
                    : <Count to={hero.value} />
                    : "-"}
                </b>
                <span>{hero?.label ? label(hero.label) : ""}</span>
                <em>{hero?.note ? label(hero.note) : ""}</em>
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
                        <span className="k">{label(k.label)}</span>
                        <i className="lead" />
                        <span className="v p-num">{v}</span>
                      </div>
                      {k.note && <div className="note">{noteText(k.note)}</div>}
                    </div>
                  );
                })}
              </div>
              {d.state !== "ok" && (
                <div className="p-note">
                  <b>{t(d.state === "nothing_imported" ? "stat.nothingImportedTitle" : "stat.noDataTitle")}</b>{" "}
                  {t(d.state === "nothing_imported" ? "stat.nothingImportedBody" : "stat.outsideBody")
                    .replace("{src}", label(SRC_NAME[d.source]))
                    .replace("{first}", day(d.range.first))
                    .replace("{last}", day(d.range.last))}
                </div>
              )}
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">{tf("stat.ranked", { tab: label(tab?.label ?? "") })}</span>
                <span className="p-lb p-lb-2">
                  {d.tabs.map((x, i) => (
                    <button key={x.id} className="p-tab" style={{ marginLeft: 10, color: i === tabIdx ? "var(--ink)" : undefined, borderBottom: i === tabIdx ? "1px solid var(--ink)" : "1px solid transparent", paddingBottom: 2, letterSpacing: "0.14em", fontSize: 9.5 }}
                      onClick={() => { setTabIdx(i); setRankBy("count"); }}>{label(x.label)}</button>
                  ))}
                </span>
              </div>
              {both && (
                <div style={{ display: "flex", gap: 12, marginBottom: 8, alignItems: "baseline" }}>
                  <span className="p-lb p-lb-2">{t("stat.rankBy")}</span>
                  <button className="p-tab" onClick={() => setRankBy("count")} style={{ color: rankBy === "count" ? "var(--ink)" : undefined, borderBottom: rankBy === "count" ? "1px solid var(--ink)" : "1px solid transparent", paddingBottom: 2, letterSpacing: "0.14em", fontSize: 9.5 }}>{tab?.count_label ? label(tab.count_label) : ""}</button>
                  <button className="p-tab" onClick={() => setRankBy("weight")} style={{ color: rankBy === "weight" ? "var(--ink)" : undefined, borderBottom: rankBy === "weight" ? "1px solid var(--ink)" : "1px solid transparent", paddingBottom: 2, letterSpacing: "0.14em", fontSize: 9.5 }}>{t(vk === "count" ? "stat.size" : "stat.time")}</button>
                </div>
              )}
              {rows.length === 0 ? (
                <div className="p-empty">
                  {tf("stat.noRows", { what: t(NO_ROWS[source]) })}
                  <div style={{ marginTop: 6, color: "var(--faint)" }}>
                    {t("stat.dbInUse")} <code>{d.db.path || t("stat.unknownFile")}</code>{locale() === "ar" ? "،" : ","} {tf("stat.rowsTotal", { n: fmtN(d.db.total_rows) })}
                    {d.db.total_rows === 0 && " " + t("stat.wrongFile")}
                  </div>
                  {source === "spotify" && <div style={{ marginTop: 6 }}>{t("stat.importExport")} <code>wrapped spotify import PATH</code></div>}
                  {source === "youtube" && <div style={{ marginTop: 6 }}>{t("stat.importTakeout")} <code>wrapped youtube import PATH</code></div>}
                  {source === "github" && <div style={{ marginTop: 6 }}>{t("stat.sync")} <code>wrapped github sync --user NAME</code></div>}
                  {source === "screen" && <div style={{ marginTop: 6 }}>{t("stat.runTrack")}</div>}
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
                {tab?.note ? label(tab.note) : tf("stat.topN", { n: rows.length, by: by === "count" ? (tab?.count_label ? label(tab.count_label) : "") : t(vk === "count" ? "stat.size" : "stat.time") })}
              </div>
            </section>

          </div>

          <div>
            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">{t("stat.rhythm")}</span>
                <span className="p-lb p-lb-2">{peak === null ? t("stat.peakNone") : tf("stat.peak", { h: hourLabel(peak) })}</span>
              </div>
              <div className="p-chart">
                {d.by_hour.map((v, i) => {
                  const pct = v / Math.max(...d.by_hour, 1);
                  return (
                    <span key={i} title={`${hourLabel(i)}: ${v ? fmtValue(vk, v) : t("stat.nothing")}`}>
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
                    <div key={i} title={`${wd[i]}: ${v ? fmtValue(vk, v) : t("stat.nothing")}`}>
                      <i className="ht p-print" style={{ height: `${Math.max(4, pct * 100)}%`, ["--r" as string]: `${(0.7 + 1.4 * pct).toFixed(2)}px`, ["--i" as string]: i + 24, opacity: i === wdPeak ? 1 : 0.8 }} />
                      <span className="p-lb p-lb-2">{wdShort ? wdShort[i] : wd[i].slice(0, 2)}</span>
                    </div>
                  );
                })}
              </div>
            </section>


            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">{t("stat.gauges")}</span>
                <span className="p-lb p-lb-2">{label(d.label)}</span>
              </div>
              <div className="p-rings">
                {d.coverage && <DotRing pct={d.coverage.pct / 100} value={`${d.coverage.pct}%`} sub={t("stat.seen")} label={t("stat.coverageLabel")} />}
                <DotRing pct={d.heatmap.total_days ? d.heatmap.active_days / d.heatmap.total_days : 0} value={fmtN(d.heatmap.active_days)} sub={`/${d.heatmap.total_days}`} label={t("stat.daysActive")} />
                <DotRing pct={peak === null ? 0 : (peak + 1) / 24} value={peak === null ? "-" : hourMono(peak)} label={t("stat.peakHour")} />
                <DotRing pct={topShare} value={`${Math.round(topShare * 100)}%`} sub={t("stat.top")} label={t("stat.topShare")} />
              </div>
            </section>

            {d.coverage && (
              <section className="p-sec">
                <div className="p-sechead">
                  <span className="p-lb">{t("stat.coverage")}</span>
                  <span className="p-lb p-lb-2">{tf("stat.daysCount", { a: d.coverage.days_covered, b: d.coverage.days_in_period })}</span>
                </div>
                <div className="p-cov">
                  {d.coverage.days.map((x) => (
                    <i
                      key={x.date}
                      className="ht"
                      title={tf("stat.dayTip", { date: x.date, min: x.minutes })}
                      style={{ height: `${x.minutes > 0 ? Math.max(12, Math.min(100, (x.minutes / 1440) * 100)) : 4}%`, ["--r" as string]: x.minutes > 0 ? "1.1px" : "0.6px", opacity: x.minutes > 0 ? 1 : 0.4 }}
                    />
                  ))}
                </div>
                <p style={{ margin: 0, fontSize: 11.5, color: "var(--faint)", lineHeight: 1.5 }}>
                  {tf("stat.covLine", { m: counted(d.coverage.minutes_covered, ["minute", "minutes"], ["دقيقة واحدة", "دقيقتين", "دقايق", "دقيقة"]), d: d.coverage.days_covered, t: d.coverage.days_in_period, p: d.coverage.pct, since: day(d.coverage.since) })}{d.coverage.truncated ? t("stat.covTrunc") : ""}
                </p>
              </section>
            )}

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">{tf("stat.recent", { recent: recentTitle })}</span>
                <span className="p-lb p-lb-2">{counted(d.recent.length, ["item", "items"], ["عنصر واحد", "عنصرين", "عناصر", "عنصر"])}</span>
              </div>
              {d.recent.length === 0 ? <div className="p-empty">{t("stat.nothingYet")}</div> : (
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
                    <span className="p-lb">{t("stat.year")}</span>
                    <span className="p-lb p-lb-2">{tf("stat.daysCount", { a: d.heatmap.active_days, b: d.heatmap.total_days })}</span>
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
                          title={`${x.date}: ${x.v ? fmtValue(vk, x.v) : t("stat.nothing")}`}
                          style={{ ["--r" as string]: `${(0.85 + 1.1 * k).toFixed(2)}px`, ["--o" as string]: `${x.v === 0 ? 0.45 : 0.6 + 0.4 * k}`, ["--i" as string]: Math.floor(i / 7) }}
                        />
                      );
                    })}
                  </div>
                  <p style={{ margin: 0, maxWidth: 260, fontSize: 11.5, lineHeight: 1.5, color: "var(--faint)" }}>
                    {tf("stat.yearNote", { a: d.heatmap.active_days, b: d.heatmap.total_days })}
                  </p>
                  </div>
                </section>
      )}

      {d && (
        <div className="p-foot">
          <p><span className="p-lb">{t("stat.footSource")}</span>{label(SRC_NAME[d.source])} · {label(d.label)}</p>
          <p><span className="p-lb">{t("stat.footState")}</span>{t(d.state === "ok" ? "stat.stateOk" : d.state === "nothing_imported" ? "stat.stateNone" : "stat.stateOut")}</p>
          <p><span className="p-lb">{t("stat.footRows")}</span>{fmtN(d.db.total_rows)} {locale() === "ar" ? "في" : "in"} <code className="p-mono">{d.db.path ? d.db.path.split(/[\\/]/).pop() : t("stat.unknownFile")}</code></p>
          <p><span className="p-lb">{t("stat.footPeak")}</span>{peak === null ? t("stat.noData") : `${hourMono(peak)} · ${fmtValue(vk, d.by_hour[peak])}`}</p>
          <p><span className="p-lb">{t("stat.footBusiest")}</span>{wdPeak === null ? t("stat.noData") : `${wd[wdPeak]} · ${fmtValue(vk, d.by_weekday[wdPeak])}`}</p>
          <p><span className="p-lb">{t("stat.footTop")}</span>{rows.length ? rows[0].name : t("stat.none")}</p>
          <p><span className="p-lb">{t("stat.footElsewhere")}</span><span dir="ltr">{o ? `${o.youtube_videos} YouTube · ${o.github_commits} GitHub` : "-"}{o ? ` · ${compact(o.spotify_ms)} Spotify · ${compact(o.screen_secs * 1000)} screen` : ""}</span></p>
          <p><span className="p-lb">{t("stat.footCaveats")}</span>{d.caveats.map(label).join(" ")}</p>
          <p><span className="p-lb">{t("stat.footUnavailable")}</span>{d.unavailable.map(label).join(locale() === "ar" ? "، " : ", ")}.</p>
        </div>
      )}

      <Wordmark />
    </Paper>
  );
}
