import { useEffect, useState } from "react";
import type { Recap, Scope } from "./types";
import type { View } from "./Print";
import Wrapped from "./Wrapped";
import DataView from "./Data";
import Dashboard from "./Dashboard";
import StatsView from "./Stats";

type Site = { host: string; name: string; color: string; today_minutes: number; week_minutes: number; has_icon?: boolean };

const hashGet = (re: RegExp) => re.exec(location.hash)?.[1];

export default function App() {
  const [scope, setScope] = useState<Scope>(() => (hashGet(/scope=(week|lastweek|month|year)/) as Scope) || "week");
  const [data, setData] = useState<Recap | null>(null);
  const [err, setErr] = useState("");
  const [sites, setSites] = useState<Site[]>([]);
  const [view, setView] = useState<View>(() => {
    if (location.hash.includes("view=data")) return "data";
    if (location.hash.includes("view=dashboard")) return "dashboard";
    if (location.hash.includes("view=wrapped") || /slide=/.test(location.hash)) return "wrapped";
    return "stats";
  });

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

  if (view === "data") return <DataView go={setView} />;
  if (view === "stats") return <StatsView go={setView} />;
  if (view === "wrapped") return <Wrapped data={data} err={err} scope={scope} setScope={setScope} go={setView} />;
  return <Dashboard data={data} err={err} scope={scope} setScope={setScope} sites={sites} go={setView} />;
}
