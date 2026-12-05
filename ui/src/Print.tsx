import { useEffect, useRef, useState } from "react";
import TrackerPill from "./Tracker";
import "./fonts/fonts.css";
import "./print.css";
import { getSetting, setSetting } from "./settings";
import { locale, setLocale, t, useLocale, type Key } from "./i18n";

/** The print layer's shared furniture: one substrate, one top bar, one wordmark.
 *
 *  Every page sits on the same paper, so the theme lives on <html> and is set
 *  before React paints: the first frame is already the right colour, and a
 *  page that mounts later cannot flash the old background. */

export type Theme = "dark" | "light";
export type View = "stats" | "dashboard" | "wrapped" | "data";

const THEME_KEY = "uw-theme";
const hashGet = (re: RegExp) => re.exec(location.hash)?.[1];

/** Screenshots and tests add #static: no count-ups, no print-in. */
export const STATIC = /(^|[#&?])static\b/.test(location.hash);
export const reducedMotion = () =>
  STATIC || (typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches);

export function readTheme(): Theme {
  const forced = hashGet(/theme=(dark|light)/);
  if (forced === "dark" || forced === "light") return forced;
  const kept = getSetting("ui.theme", "");
  if (kept === "dark" || kept === "light") return kept;
  try {
    const saved = localStorage.getItem(THEME_KEY);
    if (saved === "dark" || saved === "light") return saved;
  } catch { /* private mode */ }
  return typeof matchMedia !== "undefined" && matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

/** Puts the substrate on <html> and tells the shell, so the window chrome follows the sheet.
 *  Runs once at import for the first frame, and again once the stored preferences are in. */
export function applyTheme(): Theme {
  const t = readTheme();
  document.documentElement.dataset.theme = t;
  reportTheme(t);
  return t;
}

applyTheme();

/** Tells the shell which theme the page is showing, so the window chrome matches the sheet. */
export function reportTheme(t: Theme) {
  fetch("/api/ui-theme", {
    method: "POST",
    headers: { "X-Wrapped": "1", "Content-Type": "application/json" },
    body: JSON.stringify({ theme: t }),
  }).catch(() => { /* the shell falls back to the OS theme */ });
}

/** The chosen substrate: system preference first, then the stored choice. */
export function useTheme(): [Theme, () => void] {
  const [theme, setTheme] = useState<Theme>(readTheme);
  const flip = () => {
    const next: Theme = theme === "dark" ? "light" : "dark";
    setTheme(next);
    document.documentElement.dataset.theme = next;
    reportTheme(next);
    setSetting("ui.theme", next);
    try { localStorage.setItem(THEME_KEY, next); } catch { /* private mode */ }
  };
  return [theme, flip];
}

export const NAV: [View, string][] = [
  ["stats", "Stats"],
  ["dashboard", "Dashboard"],
  ["wrapped", "Wrapped"],
  ["data", "Data"],
];

export function PrintTop({ view, go }: { view: View; go: (v: View) => void }) {
  const [theme, flip] = useTheme();
  const lang = useLocale();
  return (
    <div className="p-top">
      <span className="p-mark">Universal Wrapped</span>
      <nav className="p-nav">
        {NAV.map(([v]) => (
          <button key={v} className={v === view ? "on" : ""} onClick={() => go(v)} aria-current={v === view ? "page" : undefined}>
            {t(`nav.${v}` as Key)}
          </button>
        ))}
      </nav>
      <div className="p-topright">
        <button className="p-toggle" onClick={() => setLocale(lang === "ar" ? "en" : "ar")} aria-label={t("lang.aria")}>
          {t("lang.other")}
        </button>
        <button className="p-toggle" onClick={flip} aria-label={`Switch to ${theme === "dark" ? "light" : "dark"} mode`}>
          {theme === "dark" ? t("mode.light") : t("mode.dark")}
        </button>
        <TrackerPill />
      </div>
    </div>
  );
}

/** Giant faint wordmark, cropped by the page edge. */
export function Wordmark() {
  return <div className="p-wordmark" aria-hidden="true">Universal Wrapped</div>;
}

/** Counts from 0 up to `to` with an ease-out curve. Static under #static. */
export function Count({ to, ms = 900, fmt }: { to: number; ms?: number; fmt?: (v: number) => string }) {
  const [v, setV] = useState(reducedMotion() ? to : 0);
  const raf = useRef(0);
  useEffect(() => {
    if (reducedMotion() || to === 0) { setV(to); return; }
    const t0 = performance.now();
    const tick = (t: number) => {
      const k = Math.min(1, (t - t0) / ms);
      setV(to * (1 - Math.pow(1 - k, 3)));
      if (k < 1) raf.current = requestAnimationFrame(tick);
    };
    raf.current = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf.current);
  }, [to, ms]);
  return <>{fmt ? fmt(v) : Math.round(v).toLocaleString("en-US")}</>;
}

/* ---------- formatting shared by every page ---------- */
export const fmtN = (n: number) => Math.round(n).toLocaleString("en-US");
export const plural = (n: number, w: string) => `${fmtN(n)} ${w}${Math.round(n) === 1 ? "" : "s"}`;

export function dur(ms: number): { big: string; small: string } {
  const secs = Math.round(ms / 1000);
  // Under a minute the seconds are the honest number: 40 seconds printed as "1m" overstates it.
  if (secs < 60) {
    if (locale() === "ar") {
      const noun = secs === 1 ? "ثانية" : secs === 2 ? "ثانيتين" : secs >= 3 && secs <= 10 ? "ثواني" : "ثانية";
      return secs === 2 ? { big: "", small: noun } : { big: String(secs), small: noun };
    }
    return { big: String(secs), small: "s" };
  }
  const m = Math.round(ms / 60000), h = Math.floor(m / 60);
  if (locale() === "ar") {
    // A unit is a word, not a letter: a person reads 3 دقايق, and the noun follows the count.
    const mins = (n: number) => (n === 1 ? "دقيقة" : n === 2 ? "دقيقتين" : n >= 3 && n <= 10 ? "دقايق" : "دقيقة");
    if (h > 0) {
      const hours = h === 1 ? "ساعة" : h === 2 ? "ساعتين" : "ساعات";
      const rest = m % 60;
      const tail = rest === 0 ? hours : `${hours} و${String(rest).padStart(2, "0")} ${mins(rest)}`;
      // ساعتين already carries the two, so the digit would read "2 ساعتين".
      return { big: h <= 2 ? "" : String(h), small: tail };
    }
    // دقيقة and دقيقتين already carry the count.
    return { big: m <= 2 ? "" : String(m), small: mins(m) };
  }
  return h > 0 ? { big: String(h), small: `h ${String(m % 60).padStart(2, "0")}m` } : { big: String(m), small: "m" };
}
export const durText = (ms: number) => { const d = dur(ms); return locale() === "ar" ? `${d.big} ${d.small}` : `${d.big}${d.small}`; };

export function hm(secs: number): string {
  const h = Math.floor(secs / 3600), m = Math.round((secs % 3600) / 60);
  if (locale() === "ar") {
    // A person says ساعتين and دقايق, not 2 ساعة and 3 دقيقة: the noun follows the count.
    const noun = (n: number, one: string, two: string, few: string, many: string) =>
      n === 1 ? one : n === 2 ? two : n >= 3 && n <= 10 ? `${n} ${few}` : `${n} ${many}`;
    const hh = noun(h, "ساعة", "ساعتين", "ساعات", "ساعة");
    const mm = noun(m, "دقيقة", "دقيقتين", "دقايق", "دقيقة");
    if (h === 0) return mm;
    return m === 0 ? hh : `${hh} و${mm}`;
  }
  return h > 0 ? `${h}h ${String(m).padStart(2, "0")}m` : `${m}m`;
}

export function ago(ts: number): string {
  if (!ts) return locale() === "ar" ? "ولا مرة" : "never";
  const s = Math.max(0, Date.now() / 1000 - ts);
  if (locale() === "ar") {
    const noun = (n: number, one: string, two: string, few: string, many: string) =>
      n === 1 ? one : n === 2 ? two : n >= 3 && n <= 10 ? `${n} ${few}` : `${n} ${many}`;
    if (s < 3600) return `من ${noun(Math.max(1, Math.round(s / 60)), "دقيقة", "دقيقتين", "دقايق", "دقيقة")}`;
    if (s < 86400) return `من ${noun(Math.round(s / 3600), "ساعة", "ساعتين", "ساعات", "ساعة")}`;
    return `من ${noun(Math.round(s / 86400), "يوم", "يومين", "أيام", "يوم")}`;
  }
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} hr ago`;
  return `${Math.round(s / 86400)} d ago`;
}

/** A page-level shell: the paper, the grain, the top bar. */
/** Which file the page is reading, and a loud line when another database is also on this PC.
 *  One canonical file now, so this should stay quiet; it speaks up when it should not be quiet. */
function Where() {
  const [info, setInfo] = useState<{ path?: string; stray?: string[] } | null>(null);
  const [busy, setBusy] = useState("");
  const [done, setDone] = useState<{ path: string; msg: string; ok: boolean } | null>(null);
  useEffect(() => {
    fetch("/api/info").then((r) => r.json()).then((d) => setInfo(d.db ?? null)).catch(() => setInfo(null));
  }, []);
  if (!info?.path) return null;
  const stray = (info.stray ?? []).filter((p) => p !== done?.path);
  if (stray.length === 0 && !done) return null;
  const merge = async (path: string) => {
    setBusy(path);
    try {
      const r = await fetch("/api/merge-stray", {
        method: "POST",
        headers: { "Content-Type": "application/json", "x-wrapped": "1" },
        body: JSON.stringify({ path }),
      });
      const d = await r.json();
      setDone({ path, msg: d.message ?? d.error ?? "The merge did not go through.", ok: !!d.ok });
    } catch {
      setDone({ path, msg: "The merge did not go through.", ok: false });
    }
    setBusy("");
  };
  return (
    <>
      {stray.map((p) => (
        <div className="p-note" key={p} style={{ margin: "10px 30px 0", borderColor: "var(--acc)" }}>
          <b>Reading {info.path}.</b> A second database is on this PC at <b>{p}</b>, and it is not the one in use.{" "}
          <button className="p-btn p-btn-sm" disabled={busy === p} onClick={() => merge(p)}>
            {busy === p ? "Merging..." : "Merge it into this file"}
          </button>{" "}
          Its rows come in and nothing is deleted. A minute counted in both files still counts once.
        </div>
      ))}
      {done && (
        <div className="p-note" style={{ margin: "10px 30px 0", borderColor: done.ok ? "var(--l2)" : "var(--acc)" }}>
          <b>{done.ok ? "Merged into" : "Not merged into"} {info.path}.</b> {done.msg}
          {done.ok ? (
            <>
              {" "}The old file is still on disk; delete it once the numbers look right.{" "}
              <button className="p-btn p-btn-sm" onClick={() => location.reload()}>Reload the page</button>
            </>
          ) : null}
        </div>
      )}
    </>
  );
}

/** Which file this page is reading. A page reading a database the person did not mean prints
 *  honest numbers about the wrong life, so the path is printed on the paper, not only on Data. */
function DbFile() {
  const [p, setP] = useState("");
  useEffect(() => {
    fetch("/api/info")
      .then((r) => r.json())
      .then((j) => setP(String((j.db && j.db.path) || "")))
      .catch(() => setP(""));
  }, []);
  if (!p) return null;
  return (
    <div className="p-dbfile">
      <span className="p-lb">{t("label.dbFile")}</span>
      <span dir="ltr">{p}</span>
    </div>
  );
}

export function Paper({ view, go, children, src }: { view: View; go: (v: View) => void; children: React.ReactNode; src?: string }) {
  return (
    <div className={`p-app${STATIC ? " g-static" : ""}`} data-src={src}>
      <PrintTop view={view} go={go} />
      <Where />
      {children}
      <DbFile />
    </div>
  );
}

/** A month picker for the printed report: two hairline arrows around the month
 *  name. Stepping is bounded at the current month, because a month that has not
 *  happened holds no record. */
export function MonthStepper({ month, setMonth }: { month: string; setMonth: (m: string) => void }) {
  const [y, m] = month.split("-").map(Number);
  const label = new Date(y, m - 1, 1).toLocaleDateString("en-GB", { month: "long", year: "numeric" });
  const now = new Date();
  const atNow = y > now.getFullYear() || (y === now.getFullYear() && m >= now.getMonth() + 1);
  const shift = (d: number) => {
    const dt = new Date(y, m - 1 + d, 1);
    setMonth(`${dt.getFullYear()}-${String(dt.getMonth() + 1).padStart(2, "0")}`);
  };
  return (
    <div className="p-month">
      <button className="p-btn p-btn-sm" onClick={() => shift(-1)} aria-label="Previous month">&#8592;</button>
      <span className="p-lb" style={{ letterSpacing: "0.14em" }}>{label}</span>
      <button className="p-btn p-btn-sm" disabled={atNow} onClick={() => shift(1)} aria-label="Next month">&#8594;</button>
    </div>
  );
}

/** "November" for a YYYY-MM, for the Wrapped cover. */
export function monthName(month: string): string {
  const [y, m] = month.split("-").map(Number);
  return new Date(y, m - 1, 1).toLocaleDateString("en-GB", { month: "long" });
}
