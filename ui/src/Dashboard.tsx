import type { NowWatching, Recap, Scope } from "./types";
import { Count, MonthStepper, Paper, Wordmark, ago, dur, fmtN, hm, plural } from "./Print";
import { counted, monthWord, t, tf, useLocale, type Key } from "./i18n";

type Site = { host: string; name: string; color: string; today_minutes: number; week_minutes: number; has_icon?: boolean };

/** Rows with a printed dot-screen bar. The bar's dot radius carries the value,
 *  so a short bar still reads as a quantity rather than a texture. */
function Rows({ items, fmt, limit = 6 }: { items: { name: string; value: number }[]; fmt: (v: number) => string; limit?: number }) {
  if (!items.length) return <div className="p-empty">{t("dash.nothingYet")}</div>;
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
  const lang = useLocale();
  const d = data;
  const topApp = d?.screen.top_apps[0];
  const topShare = d && d.screen.seconds > 0 && topApp ? topApp.value / d.screen.seconds : 0;
  const TABS: [Scope, string][] = [["week", t("tab.week")], ["lastweek", t("tab.lastweek")], ["month", t("tab.month")], ["year", t("tab.year")]];
  const WORD: Record<Scope, string> = { week: t("period.week"), lastweek: t("period.lastweek"), month: t("period.month"), year: t("period.year") };
  const label = d ? (scope === "month" ? monthWord(month) : WORD[scope]) : "loading";
  const APPS: [string, string] = ["app", "apps"];
  const AR_APPS: [string, string, string, string] = ["تطبيق واحد", "تطبيقين", "تطبيقات", "تطبيق"];
  const PLAYS: [string, string] = ["play", "plays"];
  const AR_PLAYS: [string, string, string, string] = ["تشغيل واحد", "تشغيلتين", "مرات تشغيل", "تشغيل"];
  const VIDEOS: [string, string] = ["video", "videos"];
  const AR_VIDEOS: [string, string, string, string] = ["فيديو واحد", "فيديوين", "فيديوهات", "فيديو"];
  const COMMITS: [string, string] = ["commit", "commits"];
  const AR_COMMITS: [string, string, string, string] = ["كوميت واحد", "كوميتين", "كوميتات", "كوميت"];
  const SAMPLES: [string, string] = ["sample", "samples"];
  const AR_SAMPLES: [string, string, string, string] = ["عينة واحدة", "عينتين", "عينات", "عينة"];

  return (
    <Paper view="dashboard" go={go}>
      <div className="p-mast">
        <div>
          <span className="p-lb">Page 02 / The whole sheet</span>
          <h1 className="p-disp">{t("title.dashboard")}</h1>
          <p className="p-ital">{tf("dash.subtitle", { period: label })}</p>
        </div>
        <div>
          <span className="p-lb">{t("label.period")}</span>
          <div className="p-periods">
            {TABS.map(([s, l]) => (
              <button key={s} className={s === scope ? "on" : ""} onClick={() => setScope(s)} aria-pressed={s === scope}>{l}</button>
            ))}
          </div>
          {scope === "month" && <MonthStepper month={month} setMonth={setMonth} />}
          <p style={{ margin: "18px 0 0", fontSize: 11.5, lineHeight: 1.55, color: "var(--faint)" }}>
            {t("dash.noEstimate")}
          </p>
        </div>
      </div>

      {err && <div className="p-note" style={{ margin: "18px 30px 0" }}>{err}</div>}

      {d && (
        <div className="p-cols">
          <div>
            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">01 / {t("wrap.screen")}</span>
                <span className="p-lb p-lb-2">{d.screen.top_apps.length ? counted(d.screen.top_apps.length, APPS, AR_APPS) : t("dash.noAppsSeen")}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">
                  {d.screen.seconds > 0 ? (
                    <>
                      <Count to={Number(dur(d.screen.seconds * 1000).big)} />
                      <small style={{ fontSize: "0.34em", fontFamily: '"Space Mono", "UW Arabic Text", monospace', letterSpacing: 0 }}>{dur(d.screen.seconds * 1000).small}</small>
                    </>
                  ) : "-"}
                </b>
                <span>{t("dash.atTheScreen")}</span>
                <em>{topApp ? tf("dash.topAppShare", { name: topApp.name, p: Math.round(topShare * 100) }) : t("dash.noSamplesPeriod")}</em>
              </div>
              {d.screen.top_apps.length > 0 ? (
                <Rows items={d.screen.top_apps} fmt={(v) => hm(v)} />
              ) : (
                <div className="p-note">
                  <b>{d.db.samples === 0 ? t("dash.emptyDb") : t("dash.emptyPeriod")}</b>{" "}
                  {d.db.samples === 0
                    ? t("dash.emptyDbHow")
                    : tf("dash.lastSampleQ", { when: new Date(d.db.last_sample_ts * 1000).toLocaleString(lang === "ar" ? "ar-EG" : "en-GB") })}
                </div>
              )}
              <div className="p-lb p-lb-2" style={{ marginTop: 10, letterSpacing: "0.12em" }}>
                {t("dash.sampledNote")}
              </div>
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">02 / {t("wrap.listening")}</span>
                <span className="p-lb p-lb-2">{d.spotify.plays ? counted(d.spotify.plays, PLAYS, AR_PLAYS) : t("wrap.noPlays")}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">
                  {d.spotify.ms > 0 ? (
                    <>
                      <Count to={Number(dur(d.spotify.ms).big)} />
                      <small style={{ fontSize: "0.34em", fontFamily: '"Space Mono", "UW Arabic Text", monospace', letterSpacing: 0 }}>{dur(d.spotify.ms).small}</small>
                    </>
                  ) : "-"}
                </b>
                <span>{t("dash.ofMusic")}</span>
                <em>{d.spotify.top_artists[0] ? tf("dash.mostOfIt", { name: d.spotify.top_artists[0].name }) : t("dash.nothingPeriod")}</em>
              </div>
              <div className="p-kvrow" style={{ marginTop: 4 }}>
                <div className="p-kv">
                  <span className="k">{t("dash.withMusicOn")}</span>
                  <i className="lead" />
                  <span className="v p-num" style={{ fontSize: 14 }}>
                    {d.cross && d.cross.tracked_secs > 0 ? `${Math.round(d.cross.share)}%` : "-"}
                  </span>
                </div>
                <div className="note">
                  {d.cross && d.cross.tracked_secs > 0
                    ? tf("dash.crossNote", { music: hm(d.cross.music_secs), tracked: hm(d.cross.tracked_secs) })
                    : t("dash.crossNeed")}
                </div>
              </div>
              {d.spotify.top_artists.length > 0 ? (
                <Rows items={d.spotify.top_artists} fmt={(v) => hm(v / 1000)} limit={5} />
              ) : (
                <div className="p-empty">{t("dash.noPlaysImport")}</div>
              )}
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">03 / {t("dash.websites")}</span>
                <span className="p-lb p-lb-2">{tf("dash.tracked", { n: fmtN(sites.length) })}</span>
              </div>
              {sites.length === 0 ? (
                <div className="p-empty">
                  {now
                    ? t("dash.extReporting")
                    : t("dash.extNothing")}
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
                      <span className="v p-num" style={{ fontSize: 13 }}>{hm(s.today_minutes * 60)}<small>{t("dash.today")}</small></span>
                    </div>
                  ))}
                </div>
              )}
            </section>
          </div>

          <div>
            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">04 / {t("wrap.committing")}</span>
                <span className="p-lb p-lb-2">{!d.github.synced ? t("wrap.notSynced") : d.github.events ? counted(d.github.events, ["event", "events"], ["إيفنت واحد", "إيفنتين", "إيفنتات", "إيفنت"]) : t("wrap.noData")}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">{d.github.synced ? <Count to={d.github.commits} /> : "-"}</b>
                <span>{t("dash.commits")}</span>
                <em>{d.github.top_repos[0] ? tf("wrap.mostIn", { name: d.github.top_repos[0].name }) : ""}</em>
              </div>
              {d.github.synced ? (
                <>
                  {d.github.top_repos.length > 0 && <Rows items={d.github.top_repos} fmt={(v) => counted(v, COMMITS, AR_COMMITS)} limit={5} />}
                  {d.github.languages.length > 0 && (
                    <div className="p-kvrow" style={{ borderBottom: 0 }}>
                      <div className="p-kv">
                        <span className="k">{t("wrap.languages")}</span>
                        <i className="lead" />
                        <span className="v" style={{ fontSize: 12 }}>{d.github.languages.slice(0, 4).map((l) => l.name).join(" · ")}</span>
                      </div>
                      <div className="note">{t("dash.languagesAcross")}</div>
                    </div>
                  )}
                </>
              ) : (
                <div className="p-note">
                  <b>{t("dash.notSyncedTitle")}</b> {t("dash.notSyncedPre")}{" "}
                  <code>.\target\release\wrapped.exe github sync --user YOUR_GITHUB_USERNAME</code>{" "}
                  {t("dash.notSyncedPost")}
                </div>
              )}
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">05 / {t("wrap.watching")}</span>
                <span className="p-lb p-lb-2">{d.youtube.videos ? counted(d.youtube.videos, VIDEOS, AR_VIDEOS) : t("wrap.noData")}</span>
              </div>
              <div className="p-hero">
                <b className="p-num">{d.youtube.videos > 0 ? <Count to={d.youtube.videos} /> : "-"}</b>
                <span>{t("dash.videos")}</span>
                <em>{d.youtube.top_channels[0] ? tf("wrap.mostFrom", { name: d.youtube.top_channels[0].name }) : ""}</em>
              </div>
              {d.youtube.top_channels.length > 0 ? (
                <Rows items={d.youtube.top_channels} fmt={(v) => counted(v, VIDEOS, AR_VIDEOS)} limit={5} />
              ) : (
                <div className="p-empty">{t("dash.noWatchPeriod")}</div>
              )}
              {now && (
                <div className="p-note" style={{ marginTop: 12 }}>
                  <b>{t("dash.rightNow")}</b> {now.title || now.host}
                  <span className="p-lb p-lb-2" style={{ marginLeft: 8 }}>{now.host}</span>
                </div>
              )}
            </section>

            <section className="p-sec">
              <div className="p-sechead">
                <span className="p-lb">06 / {t("dash.theMachine")}</span>
                <span className="p-lb p-lb-2">{t("dash.behindNumbers")}</span>
              </div>
              {[
                // The path is Latin even on an Arabic sheet: an isolate keeps its slashes in order.
                [t("dash.database"), d.db.path ? d.db.path.split(/[\\/]/).pop() ?? "unknown" : "unknown", `\u202A${d.db.path ?? ""}\u202C`],
                [t("dash.screenSamples"), fmtN(d.db.samples), tf("dash.lastAgo", { ago: ago(d.db.last_sample_ts) })],
                [t("dash.commitsLabel"), fmtN(d.db.github_commits), d.github.synced ? t("dash.synced") : t("wrap.notSynced")],
                [t("dash.spotifyPlays"), fmtN(d.db.spotify_plays), t("dash.importedTracked")],
                [t("dash.youtubeLabel"), fmtN(d.db.youtube_watches), t("dash.historyLive")],
                [t("dash.sites"), fmtN(sites.length), sites.length ? t("dash.extReports") : t("dash.nothingReported")],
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
            <span className="p-lb">07 / {t("dash.stateOfRecord")}</span>
            <span className="p-lb p-lb-2">{label}</span>
          </div>
          <p className="p-lede p-drop" style={{ maxWidth: "none" }}>
            {t("dash.stateLede")}
          </p>
        </section>
      )}

      {d && (
        <div className="p-foot">
          <p><span className="p-lb">Screen time</span>{t("wrap.footScreen")}</p>
          <p><span className="p-lb">Listening</span>{t("wrap.footListening")}</p>
          <p><span className="p-lb">Watching</span>{t("wrap.footWatching")}</p>
          <p><span className="p-lb">Committing</span>{t("wrap.footCommitting")}</p>
          <p><span className="p-lb">Websites</span>{t("dash.footWebsites")}</p>
          <p><span className="p-lb">Rows in database</span>{tf("wrap.rowsLine", { s: counted(d.db.samples, SAMPLES, AR_SAMPLES), c: counted(d.db.github_commits, COMMITS, AR_COMMITS), p: counted(d.db.spotify_plays, PLAYS, AR_PLAYS), v: counted(d.db.youtube_watches, VIDEOS, AR_VIDEOS) })}</p>
          <p><span className="p-lb">State</span>{d.db.samples === 0 ? t("dash.noSamplesYet") : tf("dash.lastSample", { ago: ago(d.db.last_sample_ts) })}{d.github.synced ? "" : ` · ${t("dash.githubNotSynced")}`}</p>
          <p><span className="p-lb">Not available from these sources</span>{t("wrap.notAvailableTail")}</p>
        </div>
      )}

      <Wordmark />
    </Paper>
  );
}
