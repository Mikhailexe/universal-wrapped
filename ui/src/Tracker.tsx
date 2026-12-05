import { useEffect, useState } from "react";
import { t, tf } from "./i18n";

type Status = {
  running: boolean;
  idle: boolean;
  last_write_s_ago: number | null;
  db_error: string;
  reason?: string;
  music_error: string;
  line: string;
};

/** The tracker is the only source of live data, so its state has to be visible on the page:
 *  if it stops, nobody would otherwise notice until the numbers look thin. Polls /api/status. */
export default function TrackerPill() {
  const [s, setS] = useState<Status | null>(null);
  useEffect(() => {
    let alive = true;
    const load = () =>
      fetch("/api/status")
        .then((r) => r.json())
        .then((d) => { if (alive) setS(d as Status); })
        .catch(() => { if (alive) setS(null); });
    load();
    const t = setInterval(load, 30000);
    return () => { alive = false; clearInterval(t); };
  }, []);
  if (!s) return null;

  const ago = s.last_write_s_ago;
  let text = t("tracker.tracking");
  let tone: "ok" | "warn" | "bad" = "ok";
  /* A stopped tracker says why in plain words, because that is the failure he could hit and not
     understand: the database file could not be opened or written. */
  if (!s.running) {
    text = s.reason ? tf("tracker.stopped", { reason: s.reason }) : t("tracker.notRunning");
    tone = "bad";
  } else if (s.db_error) {
    text = s.reason ? tf("tracker.problemReason", { reason: s.reason }) : t("tracker.problem");
    tone = "bad";
  } else if (s.idle) {
    text = t("tracker.idle");
    tone = "warn";
  } else if (ago !== null && ago > 600) {
    text = tf("tracker.noData", { n: Math.round(ago / 60) });
    tone = "bad";
  } else if (ago !== null && ago > 120) {
    text = tf("tracker.lastWrite", { n: Math.round(ago / 60) });
    tone = "warn";
  }
  const detail = [s.line, s.db_error, s.music_error ? tf("tracker.music", { err: s.music_error }) : ""].filter(Boolean).join(" · ");
  return (
    <div className={`t-pill ${tone}`} title={detail}>
      <i />
      {text}
    </div>
  );
}
