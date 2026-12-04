export interface Item { name: string; value: number }
export interface DbInfo { path: string; samples: number; last_sample_ts: number; github_commits: number; spotify_plays: number; youtube_watches: number }
export interface Recap {
  db: DbInfo;
  label: string;
  screen: { seconds: number; top_apps: Item[] };
  github: { synced: boolean; commits: number; events: number; pushes: number; top_repos: Item[]; languages: Item[] };
  spotify: { ms: number; plays: number; top_artists: Item[]; top_tracks: { name: string; artist: string; value: number }[] };
  youtube: { videos: number; top_channels: Item[] };
}
export type Scope = "week" | "lastweek" | "month" | "year";

export type Period = "today" | "week" | "month" | "lastmonth" | "4weeks" | "6months" | "year" | "all";
export interface RankRow { name: string; sub: string; plays: number; ms: number }
export interface Stats {
  period: Period;
  label: string;
  kpi: { ms: number; plays: number; artists: number; tracks: number; peak_hour: number | null; change_pct: number | null };
  tracks: RankRow[];
  artists: RankRow[];
  albums: RankRow[];
  by_hour: number[];
  by_weekday: number[];
  heatmap: { days: { date: string; ms: number }[]; days_with_music: number; total_days: number };
  recent: { track: string; artist: string; ts: number }[];
  other: { screen_secs: number; youtube_videos: number; github_commits: number };
}
