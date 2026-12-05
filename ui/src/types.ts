export interface Item { name: string; value: number }
export interface DbInfo { path: string; samples: number; last_sample_ts: number; github_commits: number; spotify_plays: number; youtube_watches: number }
export interface Recap {
  db: DbInfo;
  label: string;
  screen: { seconds: number; top_apps: Item[] };
  github: { synced: boolean; commits: number; events: number; pushes: number; top_repos: Item[]; languages: Item[] };
  spotify: { ms: number; plays: number; top_artists: Item[]; top_tracks: { name: string; artist: string; value: number }[] };
  youtube: { videos: number; top_channels: Item[]; recent: { title: string; channel: string }[] };
  // Screen time against listening: the one number that needs both sources.
  cross: { tracked_secs: number; music_secs: number; share: number; plays: number };
}
export type Scope = "week" | "lastweek" | "month" | "year";

/** What the browser extension reported last, when it is recent enough to still be true. */
export interface NowWatching { title: string; host: string; url: string; minute: number; age_s: number }

export type Period = "today" | "week" | "month" | "lastmonth" | "4weeks" | "6months" | "year" | "all";
export type Source = "spotify" | "youtube" | "github" | "screen" | "other";
export interface Kpi { label: string; value: number | null; kind: "ms" | "count" | "hour" | "days"; note: string | null }
export interface RankRow { name: string; sub: string; count: number; weight: number }
export interface Tab { id: string; label: string; col: string; count_label: string | null; weight_kind: "ms" | "secs" | "bytes" | null; note: string | null; rows: RankRow[] }
export interface Stats {
  db: { path: string; total_rows: number };
  source: Source;
  period: Period;
  label: string;
  state: "ok" | "nothing_imported" | "outside_range";
  range: { first: string | null; last: string | null };
  coverage: null | {
    since: string;
    days: { date: string; minutes: number }[];
    minutes_covered: number;
    days_covered: number;
    days_in_period: number;
    expected_minutes: number;
    pct: number;
    truncated: boolean;
  };
  value_kind: "ms" | "secs" | "count";
  kpis: Kpi[];
  tabs: Tab[];
  by_hour: number[];
  by_weekday: number[];
  heatmap: { days: { date: string; v: number }[]; active_days: number; total_days: number };
  recent: { title: string; sub: string; ts: number }[];
  other: { spotify_ms: number; youtube_videos: number; github_commits: number; screen_secs: number };
  caveats: string[];
  unavailable: string[];
}
