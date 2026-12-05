import { useEffect, useState } from "react";
import type { NowWatching, Recap, Scope } from "./types";
import type { View } from "./Print";
import Wrapped from "./Wrapped";
import DataView from "./Data";
import Dashboard from "./Dashboard";
import StatsView from "./Stats";
import { getSetting, setSetting } from "./settings";
import { useLocale } from "./i18n";

type Site = { host: string; name: string; color: string; today_minutes: number; week_minutes: number; has_icon?: boolean };

const hashGet = (re: RegExp) => re.exec(location.hash)?.[1];
const thisMonth = () => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
};

export default function App() {
  useLocale(); // the language is a whole-page state: changing it re-renders every page
  const [scope, setScope] = useState<Scope>(
    () => (hashGet(/scope=(week|lastweek|month|year)/) as Scope) || (getSetting("ui.scope", "week") as Scope)
  );
  const [data, setData] = useState<Recap | null>(null);
  const [err, setErr] = useState("");
  const [sites, setSites] = useState<Site[]>([]);
  const [now, setNow] = useState<NowWatching | null>(null);
  const [month, setMonth] = useState<string>(
    () => hashGet(/month=(\d{4}-\d{2})/) ?? (getSetting("ui.month", "") || thisMonth())
  );
  const [view, setView] = useState<View>(() => {
    if (location.hash.includes("view=data")) return "data";
    if (location.hash.includes("view=dashboard")) return "dashboard";
    if (location.hash.includes("view=wrapped") || /slide=/.test(location.hash)) return "wrapped";
    if (location.hash.includes("view=stats")) return "stats";
    const kept = getSetting("ui.view", "");
    if (kept === "stats" || kept === "dashboard" || kept === "wrapped" || kept === "data") return kept;
    return "stats";
  });

  /* Every choice he makes is written back, so reopening the app lands where he left it. */
  const keepScope = (s: Scope) => { setScope(s); setSetting("ui.scope", s); };
  const keepMonth = (m: string) => { setMonth(m); setSetting("ui.month", m); };
  const keepView = (v: View) => { setView(v); setSetting("ui.view", v); };

  // The extension's latest report is what makes the "right now" line live, so it is re-read every
  // half minute instead of once at load.
  useEffect(() => {
    const load = () =>
      fetch("/api/sites")
        .then((r) => r.json())
        .then((d) => { setSites(d.sites ?? []); setNow(d.now ?? null); })
        .catch(() => {});
    load();
    const t = setInterval(load, 30000);
    return () => clearInterval(t);
  }, [scope, month]);

  useEffect(() => {
    setErr("");
    fetch(`/api/recap?scope=${scope}${scope === "month" ? `&month=${month}` : ""}`)
      .then((r) => r.json())
      .then((d) => { if (d.error) throw new Error(d.error); setData(d as Recap); })
      .catch((e: Error) => setErr(`Could not load: ${e.message}`));
  }, [scope, month]);

  if (view === "data") return <DataView go={keepView} />;
  if (view === "stats") return <StatsView go={keepView} />;
  if (view === "wrapped") return <Wrapped data={data} err={err} scope={scope} setScope={keepScope} month={month} setMonth={keepMonth} go={keepView} />;
  return <Dashboard data={data} err={err} scope={scope} setScope={keepScope} month={month} setMonth={keepMonth} sites={sites} now={now} go={keepView} />;
}
