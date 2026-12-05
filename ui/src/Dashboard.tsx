import type { NowWatching, Recap, Scope } from "./types";
import { Count, MonthStepper, Paper, Wordmark, ago, dur, fmtN, hm, plural } from "./Print";

type Site = { host: string; name: string; color: string; today_minutes: number; week_minutes: number; has_icon?: boolean };

const TABS: [Scope, string][] = [["week", "This week"], ["lastweek", "Last week"], ["month", "Month"], ["year", "This year"]];

/** Rows with a printed dot-screen bar. The bar's dot radius carries the value,
 *  so a short bar still reads as a quantity rather than a texture. */
function Rows({ items, fmt, limit = 6 }: { items: { name: string; value: number }[]; fmt: (v: number) => string; limit?: number }) {
  if (!items.length) return <div className="p-empty">Nothing yet.</div>;
  const rows = items.slice(0, limit);
  const max = Math.max(...rows.map((r) => r.value), 1);
  return (
    <table className="p-tbl">
      <tbody>
        {rows.map((r, i) => {
          const share = Math.max(2, Math.round((100 * r.value) / max));
          return (
            <tr key={r.name} className="p-anim" style={{ ["--i" as string]: i }}>
              <td className="pos">{String(i + 1).padStart(2, "0")}</td>
              <td>
                <div className="nm" title={r.name}>{r.name}</div>
                <div className="p-htbar">
                  <i className="ht" style={{ width: `${share}%`, ["--r" as string]: `${(0.7 + (share / 100) * 1.5).toFixed(2)}px` }} />
                </div>
              </td>
              <td className="v p-num">{fmt(r.value)}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

export default function Dashboard({
  data, err, scope, setScope, month, setMonth, sites, now, go,
}: {
  data: Recap | null;
  err: string;
  scope: Scope;
  setScope: (s: Scope) => void;
  month: string;
  setMonth: (m: string) => void;
  sites: Site[];
  now: NowWatching | null;
  go: (v: "stats" | "dashboard" | "wrapped" | "data") => void;
}) {
  const d = data;
  const topApp = d?.screen.top_apps[0];
  const topShare = d && d.screen.seconds > 0 && topApp ? topApp.value / d.screen.seconds : 0;
  const label = d?.label ?? "loading";

  return (
    <Paper view="dashboard" go={go}>
      <div className="p-mast">
        <div>
          <span className="p-lb">Page 02 / The whole sheet</span>
          <h1 className="p-disp">Dashboard</h1>
          <p className="p-ital">{label} · four sources, measured on this PC</p>
        </div>
        <div>
          <span className="p-lb">Period</span>
          <div className="p-periods">
            {TABS.map(([s, l]) => (
              <button key={s} className={s === scope ? "on" : ""} onClick={() => setScope(s)} aria-pressed={s === scope}>{l}</button>
            ))}
          </div>
          {scope === "month" && <MonthStepper month={month} setMonth={setMonth} />}
          <p style={{ margin: "18px 0 0", fontSize: 11.5, lineHeight: 1.55, color: "var(--faint)" }}>
            Nothing here is estimated. Time the tracker was off is missing, not zero, and every row says which source it came from.
          </p>
        </div>
      </div>

      {err && <div className="p-note" style={{ margin: "18px 30px 0" }}>{err}</div>}

      {d && (
        <div className="p-cols">
          <div>
            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">01 / Screen time</span>
                <span className="p-lb p-lb-2">{d.screen.top_apps.length ? `${d.screen.top_apps.length} apps seen` : "no apps seen"}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">
                  {d.screen.seconds > 0 ? (
                    <>
                      <Count to={Number(dur(d.screen.seconds * 1000).big)} />
                      <small style={{ fontSize: "0.34em", fontFamily: '"Space Mono", monospace', letterSpacing: 0 }}>{dur(d.screen.seconds * 1000).small}</small>
                    </>
                  ) : "-"}
                </b>
                <span>at the screen</span>
                <em>{topApp ? `${topApp.name} took ${Math.round(topShare * 100)}% of it` : "no samples in this period"}</em>
              </div>
              {d.screen.top_apps.length > 0 ? (
                <Rows items={d.screen.top_apps} fmt={(v) => hm(v)} />
              ) : (
                <div className="p-note">
                  <b>{d.db.samples === 0 ? "This database has no screen-time samples." : "No samples in this period."}</b>{" "}
                  {d.db.samples === 0
                    ? "Run wrapped track in the project folder, on the same wrapped.db as below."
                    : `Last sample: ${new Date(d.db.last_sample_ts * 1000).toLocaleString()}. Is the tracker still running?`}
                </div>
              )}
              <div className="p-lb p-lb-2" style={{ marginTop: 10, letterSpacing: "0.12em" }}>
                Sampled from the active window; gaps over 30 seconds are not counted
              </div>
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">02 / Listening</span>
                <span className="p-lb p-lb-2">{d.spotify.plays ? plural(d.spotify.plays, "play") : "no plays"}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">
                  {d.spotify.ms > 0 ? (
                    <>
                      <Count to={Number(dur(d.spotify.ms).big)} />
                      <small style={{ fontSize: "0.34em", fontFamily: '"Space Mono", monospace', letterSpacing: 0 }}>{dur(d.spotify.ms).small}</small>
                    </>
                  ) : "-"}
                </b>
                <span>of music</span>
                <em>{d.spotify.top_artists[0] ? `most of it ${d.spotify.top_artists[0].name}` : "nothing in this period"}</em>
              </div>
              <div className="p-kvrow" style={{ marginTop: 4 }}>
                <div className="p-kv">
                  <span className="k">With music on</span>
                  <i className="lead" />
                  <span className="v p-num" style={{ fontSize: 14 }}>
                    {d.cross && d.cross.tracked_secs > 0 ? `${Math.round(d.cross.share)}%` : "-"}
                  </span>
                </div>
                <div className="note">
                  {d.cross && d.cross.tracked_secs > 0
                    ? `${hm(d.cross.music_secs)} of the ${hm(d.cross.tracked_secs)} at the screen. Only two sources together can say this.`
                    : "needs screen samples and plays in the same period"}
                </div>
              </div>
              {d.spotify.top_artists.length > 0 ? (
                <Rows items={d.spotify.top_artists} fmt={(v) => hm(v / 1000)} limit={5} />
              ) : (
                <div className="p-empty">No plays in this period. Import your export on the Data page.</div>
              )}
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">03 / Websites</span>
                <span className="p-lb p-lb-2">{sites.length} tracked</span>
              </div>
              {sites.length === 0 ? (
                <div className="p-empty">
                  {now
                    ? "The extension is reporting, but no site is tracked yet. Track one on the Data page and it is counted like an app."
                    : "Nothing reported yet. Load the extension from the extension folder and the site in front of you is counted like an app."}
                </div>
              ) : (
                <div>
                  {sites.map((s, i) => (
                    <div className="p-kv" key={s.host} style={{ ["--i" as string]: i }}>
                      <span className="k" style={{ color: "var(--ink-2)", textTransform: "none", letterSpacing: "0.02em", fontSize: 12, fontFamily: '"Space Grotesk", system-ui, sans-serif' }}>
                        <i className="p-swatch" style={{ background: s.color, display: "inline-block", marginRight: 8, verticalAlign: "middle" }} />
                        {s.name}
                      </span>
                      <i className="lead" />
                      <span className="v p-num" style={{ fontSize: 13 }}>{hm(s.today_minutes * 60)}<small>today</small></span>
                    </div>
                  ))}
                </div>
              )}
            </section>
          </div>

          <div>
            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">04 / Committing</span>
                <span className="p-lb p-lb-2">{!d.github.synced ? "not synced" : d.github.events ? `${d.github.events} events` : "no events"}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">{d.github.synced ? <Count to={d.github.commits} /> : "-"}</b>
                <span>commits</span>
                <em>{d.github.top_repos[0] ? `most in ${d.github.top_repos[0].name}` : ""}</em>
              </div>
              {d.github.synced ? (
                <>
                  {d.github.top_repos.length > 0 && <Rows items={d.github.top_repos} fmt={(v) => plural(v, "commit")} limit={5} />}
                  {d.github.languages.length > 0 && (
                    <div className="p-kvrow" style={{ borderBottom: 0 }}>
                      <div className="p-kv">
                        <span className="k">Languages</span>
                        <i className="lead" />
                        <span className="v" style={{ fontSize: 12 }}>{d.github.languages.slice(0, 4).map((l) => l.name).join(" · ")}</span>
                      </div>
                      <div className="note">Across every synced repo, not just this period.</div>
                    </div>
                  )}
                </>
              ) : (
                <div className="p-note">
                  <b>Not synced yet.</b> In PowerShell, in the project folder: <code>.\target\release\wrapped.exe github sync --user YOUR_GITHUB_USERNAME</code>. A token is optional and raises the API limit from 60 to 5000 an hour.
                </div>
              )}
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">05 / Watching</span>
                <span className="p-lb p-lb-2">{d.youtube.videos ? plural(d.youtube.videos, "video") : "no videos"}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">{d.youtube.videos > 0 ? <Count to={d.youtube.videos} /> : "-"}</b>
                <span>videos</span>
                <em>{d.youtube.top_channels[0] ? `most from ${d.youtube.top_channels[0].name}` : ""}</em>
              </div>
              {d.youtube.top_channels.length > 0 ? (
                <Rows items={d.youtube.top_channels} fmt={(v) => plural(v, "video")} limit={5} />
              ) : (
                <div className="p-empty">No watch history in this period. Import your Takeout on the Data page.</div>
              )}
              {now && (
                <div className="p-note" style={{ marginTop: 12 }}>
                  <b>Right now.</b> {now.title || now.host}
                  <span className="p-lb p-lb-2" style={{ marginLeft: 8 }}>{now.host}</span>
                </div>
              )}
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">06 / The machine</span>
                <span className="p-lb p-lb-2">what is behind the numbers</span>
              </div>
              {[
                ["Database", d.db.path ? d.db.path.split(/[\\/]/).pop() ?? "unknown" : "unknown", d.db.path ?? ""],
                ["Screen samples", fmtN(d.db.samples), `last ${ago(d.db.last_sample_ts)}`],
                ["Commits", fmtN(d.db.github_commits), d.github.synced ? "synced" : "not synced"],
                ["Spotify plays", fmtN(d.db.spotify_plays), "imported and tracked"],
                ["YouTube", fmtN(d.db.youtube_watches), "history and live"],
                ["Sites", fmtN(sites.length), sites.length ? "extension reports" : "nothing reported"],
              ].map(([k, v, note]) => (
                <div className="p-kvrow" key={k}>
                  <div className="p-kv">
                    <span className="k">{k}</span>
                    <i className="lead" />
                    <span className="v p-num" style={{ fontSize: 14 }}>{v}</span>
                  </div>
                  {note && <div className="note">{note}</div>}
                </div>
              ))}
            </section>
          </div>
        </div>
      )}

      {d && (
        <section className="p-sec p-wide">
          <div className="p-sechead">
            <span className="p-lb">07 / The state of the record</span>
            <span className="p-lb p-lb-2">{label}</span>
          </div>
          <p className="p-lede p-drop" style={{ maxWidth: "none" }}>
            Four sources feed this sheet, and each one knows something the others do not. Screen time comes from the tracker on this PC;
            listening from a Spotify export plus the songs the tracker caught; watching from a YouTube takeout plus live videos; commits
            from the GitHub API. A source with nothing in the period prints a dash or says so in words. That is a gap in the record, not a
            zero, and none of these numbers is filled in to look complete.
          </p>
        </section>
      )}

      {d && (
        <div className="p-foot">
          <p><span className="p-lb">Screen time</span>Tracker samples of the active window. Gaps over 30 seconds are not counted; time the tracker was off is missing, not zero.</p>
          <p><span className="p-lb">Listening</span>Spotify export and tracked plays. Plays under 30 seconds count as skips and are left out.</p>
          <p><span className="p-lb">Watching</span>YouTube history and live captures. Videos, not minutes: no source reports watch time.</p>
          <p><span className="p-lb">Committing</span>GitHub API, the repos you pushed to recently. Languages cover all synced repos, not this period.</p>
          <p><span className="p-lb">Websites</span>Reported by the browser extension: the site in front, its address and title. Page contents are never read.</p>
          <p><span className="p-lb">Rows in database</span>{fmtN(d.db.samples)} samples · {fmtN(d.db.github_commits)} commits · {fmtN(d.db.spotify_plays)} plays · {fmtN(d.db.youtube_watches)} videos</p>
          <p><span className="p-lb">State</span>{d.db.samples === 0 ? "no tracker samples yet" : `last sample ${ago(d.db.last_sample_ts)}`}{d.github.synced ? "" : " · GitHub not synced"}</p>
          <p><span className="p-lb">Not available from these sources</span>Watch time on YouTube, app time before tracking started, and anything done on a device other than this PC.</p>
        </div>
      )}

      <Wordmark />
    </Paper>
  );
}
