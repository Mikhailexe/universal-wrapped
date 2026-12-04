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
