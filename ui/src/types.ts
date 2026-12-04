export interface Item { name: string; value: number }
export interface Recap {
  label: string;
  screen: { seconds: number; top_apps: Item[] };
  github: { synced: boolean; commits: number; events: number; pushes: number; top_repos: Item[]; languages: Item[] };
  spotify: { ms: number; plays: number; top_artists: Item[] };
  youtube: { videos: number; top_channels: Item[] };
}
export type Scope = "week" | "lastweek" | "month";
