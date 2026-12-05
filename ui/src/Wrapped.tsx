import { useMemo } from "react";
import type { Recap, Scope } from "./types";
import { Count, MonthStepper, Paper, Wordmark, dur, fmtN, hm } from "./Print";
import { counted, monthWord, t, tf, useLocale } from "./i18n";

/** Wrapped is a printed report, not a deck: one sheet you read top to bottom,
 *  with a cover, numbered sections, a ledger of the four sources and a colophon.
 *  The rule from the Stats page holds here too: a source with nothing in the
 *  period prints "no data" in words, never a zero. */

function Rank({ rows, fmt, limit = 5 }: { rows: { name: string; sub?: string; value: number }[]; fmt: (v: number) => string; limit?: number }) {
  const list = rows.slice(0, limit);
  const max = Math.max(...list.map((r) => r.value), 1);
  return (
    <table className="p-tbl">
      <tbody>
        {list.map((r, i) => {
          const share = Math.max(2, Math.round((100 * r.value) / max));
          return (
            <tr key={r.name + (r.sub ?? "")} className="p-anim" style={{ ["--i" as string]: i }}>
              <td className="pos">{String(i + 1).padStart(2, "0")}</td>
              <td>
                <div className="nm" title={r.name}>{r.name}{r.sub && <span>{r.sub}</span>}</div>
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

export default function Wrapped({
  data, err, scope, setScope, month, setMonth, go,
}: {
  data: Recap | null;
  err: string;
  scope: Scope;
  setScope: (s: Scope) => void;
  month: string;
  setMonth: (m: string) => void;
  go: (v: "stats" | "dashboard" | "wrapped" | "data") => void;
}) {
  const lang = useLocale();
  const d = data;
  const TABS: [Scope, string][] = [["week", t("tab.week")], ["lastweek", t("tab.lastweek")], ["month", t("tab.month")], ["year", t("tab.year")]];
  const WORD: Record<Scope, string> = { week: t("period.week"), lastweek: t("period.lastweek"), month: t("period.month"), year: t("period.year") };
  const word = scope === "month" ? monthWord(month) : WORD[scope];
  const short = lang === "ar" ? word : word.toLowerCase();
  // The page markers, the numerals and the table headers stay Latin; the language of the sheet is
  // the one a person reads in the sentences and the names of the sections.
  const label = d ? word : "loading";
  const NO = t("wrap.noData");
  const APPS: [string, string] = ["app", "apps"];
  const AR_APPS: [string, string, string, string] = ["تطبيق واحد", "تطبيقين", "تطبيقات", "تطبيق"];
  const PLAYS: [string, string] = ["play", "plays"];
  const AR_PLAYS: [string, string, string, string] = ["تشغيل واحد", "تشغيلتين", "مرات تشغيل", "تشغيل"];
  const VIDEOS: [string, string] = ["video", "videos"];
  const AR_VIDEOS: [string, string, string, string] = ["فيديو واحد", "فيديوين", "فيديوهات", "فيديو"];
  const COMMITS: [string, string] = ["commit", "commits"];
  const AR_COMMITS: [string, string, string, string] = ["كوميت واحد", "كوميتين", "كوميتات", "كوميت"];
  const EVENTS: [string, string] = ["event", "events"];
  const AR_EVENTS: [string, string, string, string] = ["إيفنت واحد", "إيفنتين", "إيفنتات", "إيفنت"];
  const CHANNELS: [string, string] = ["channel", "channels"];
  const AR_CHANNELS: [string, string, string, string] = ["قناة واحدة", "قناتين", "قنوات", "قناة"];

  const missing = useMemo(() => {
    if (!d) return [] as string[];
    const m: string[] = [];
    if (!(d.screen.seconds > 0)) m.push(t("wrap.missingScreen"));
    if (!(d.spotify.ms > 0)) m.push(t("wrap.missingListening"));
    if (!(d.youtube.videos > 0)) m.push(t("wrap.missingWatching"));
    if (!d.github.synced) m.push(t("wrap.missingGithubOff"));
    else if (!(d.github.commits > 0)) m.push(t("wrap.missingGithubNone"));
    return m;
  }, [d, lang]);

  const cells: { k: string; v: string; unit?: string; note: string }[] = d
    ? [
        { k: t("wrap.screen"), v: d.screen.seconds > 0 ? dur(d.screen.seconds * 1000).big : NO, unit: d.screen.seconds > 0 ? dur(d.screen.seconds * 1000).small : "", note: d.screen.top_apps.length ? counted(d.screen.top_apps.length, APPS, AR_APPS) : t("wrap.noApps") },
        { k: t("wrap.listening"), v: d.spotify.ms > 0 ? dur(d.spotify.ms).big : NO, unit: d.spotify.ms > 0 ? dur(d.spotify.ms).small : "", note: d.spotify.plays ? counted(d.spotify.plays, PLAYS, AR_PLAYS) : t("wrap.noPlays") },
        { k: t("wrap.watching"), v: d.youtube.videos > 0 ? fmtN(d.youtube.videos) : NO, note: d.youtube.top_channels.length ? counted(d.youtube.top_channels.length, CHANNELS, AR_CHANNELS) : t("wrap.noHistory") },
        { k: t("wrap.committing"), v: d.github.synced ? fmtN(d.github.commits) : NO, note: d.github.synced ? counted(d.github.events, EVENTS, AR_EVENTS) : t("wrap.notSynced") },
      ]
    : [];

  const contents: [string, string, string][] = d
    ? [
        ["01", t("wrap.screen"), d.screen.seconds > 0 ? hm(d.screen.seconds) : NO],
        ["02", t("wrap.listening"), d.spotify.ms > 0 ? `${fmtN(d.spotify.ms / 60000)} ${t("wrap.min")}` : NO],
        ["03", t("wrap.watching"), d.youtube.videos > 0 ? counted(d.youtube.videos, VIDEOS, AR_VIDEOS) : NO],
        ["04", t("wrap.committing"), d.github.synced ? counted(d.github.commits, COMMITS, AR_COMMITS) : NO],
        ["05", t("wrap.ledger"), tf("wrap.sourcesOf", { n: 4 - missing.length })],
      ]
    : [];

  if (!d) {
    return (
      <Paper view="wrapped" go={go}>
        <div className="p-mast">
          <div>
            <span className="p-lb">Page 03 / Wrapped</span>
            <h1 className="p-cover-title">{lang === "ar" ? `${word}،` : `${word},`}<em>wrapped.</em></h1>
            <p className="p-ital">{err || t("wrap.reading")}</p>
          </div>
        </div>
        <Wordmark />
      </Paper>
    );
  }

  const secScreen = (
    <section className="p-sec">
      <div className="p-sechead">
        <span className="p-lb">01 / {t("wrap.screen")}</span>
        <span className="p-lb p-lb-2">{label}</span>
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
        <span>{t("wrap.trackerRunning")}</span>
      </div>
      <p className="p-lede p-drop">
        {d.screen.seconds > 0
          ? tf("wrap.spent", {
              dur: hm(d.screen.seconds),
              period: short,
              top: d.screen.top_apps[0]
                ? tf("wrap.spentTop", { name: d.screen.top_apps[0].name, dur: hm(d.screen.top_apps[0].value) })
                : "",
            })
          : tf("wrap.nothingRecorded", { period: short })}
      </p>
      {d.screen.top_apps.length > 0 && (
        <div style={{ marginTop: 16 }}>
          <Rank rows={d.screen.top_apps.map((a) => ({ name: a.name, value: a.value }))} fmt={(v) => hm(v)} limit={6} />
        </div>
      )}
    </section>
  );

  const secListening = (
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
        <span>{t("wrap.ofListening")}</span>
      </div>
      {d.spotify.top_artists[0] ? (
        <>
          <div className="p-quote">
            <q>{d.spotify.top_artists[0].name}</q>
            <span className="p-lb">{tf("wrap.topArtist", { n: fmtN(d.spotify.top_artists[0].value / 60000) })}</span>
          </div>
          {d.spotify.top_artists.length > 1 && (
            <div style={{ marginTop: 6 }}>
              <Rank rows={d.spotify.top_artists.slice(1).map((a) => ({ name: a.name, value: a.value }))} fmt={(v) => hm(v / 1000)} limit={4} />
            </div>
          )}
          {d.spotify.top_tracks.length > 0 && (
            <div style={{ marginTop: 18 }}>
              <div className="p-lb p-lb-2" style={{ marginBottom: 6 }}>{t("wrap.tracks")}</div>
              {d.spotify.top_tracks.slice(0, 5).map((track, i) => (
                <div className="p-kv" key={track.name + track.artist} style={{ ["--i" as string]: i }}>
                  <span className="k" style={{ textTransform: "none", letterSpacing: "0.01em", fontFamily: '"Space Grotesk", system-ui, sans-serif', fontSize: 12.5, color: "var(--ink)" }}>
                    {track.name}<span style={{ color: "var(--faint)", fontSize: 11, marginLeft: 7 }}>{track.artist}</span>
                  </span>
                  <i className="lead" />
                  <span className="v p-num" style={{ fontSize: 13 }}>{track.value}<small>{t("wrap.plays")}</small></span>
                </div>
              ))}
            </div>
          )}
        </>
      ) : (
        <p className="p-lede">
          {t("wrap.nothingPlayed")}
        </p>
      )}
    </section>
  );

  const secWatching = (
    <section className="p-sec">
      <div className="p-sechead">
        <span className="p-lb">03 / {t("wrap.watching")}</span>
        <span className="p-lb p-lb-2">{d.youtube.videos > 0 ? counted(d.youtube.videos, VIDEOS, AR_VIDEOS) : NO}</span>
      </div>
      <div className="p-hero">
        <b className="p-num">{d.youtube.videos > 0 ? <Count to={d.youtube.videos} /> : "-"}</b>
        <span>{t("wrap.videosWatched")}</span>
        <em>{d.youtube.top_channels[0] ? tf("wrap.mostFrom", { name: d.youtube.top_channels[0].name }) : ""}</em>
      </div>
      <p className="p-lede">
        {d.youtube.videos > 0
          ? t("wrap.watchNote")
          : t("wrap.noWatch")}
      </p>
      {d.youtube.top_channels.length > 0 && (
        <div style={{ marginTop: 14 }}>
          <Rank rows={d.youtube.top_channels.map((c) => ({ name: c.name, value: c.value }))} fmt={(v) => counted(v, VIDEOS, AR_VIDEOS)} />
        </div>
      )}
      {d.youtube.recent.length > 0 && (
        <div style={{ marginTop: 18 }}>
          <div className="p-lb" style={{ letterSpacing: "0.12em" }}>{t("wrap.recent")}</div>
          <table className="p-tbl">
            <tbody>
              {d.youtube.recent.map((v, i) => (
                <tr key={`${v.title}-${i}`} className="p-anim" style={{ ["--i" as string]: i }}>
                  <td className="pos">{String(i + 1).padStart(2, "0")}</td>
                  <td>
                    <div className="nm" title={v.title}>
                      {v.title}
                      {v.channel && <span>{v.channel}</span>}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );

  const secCommitting = (
    <section className="p-sec">
      <div className="p-sechead">
        <span className="p-lb">04 / {t("wrap.committing")}</span>
        <span className="p-lb p-lb-2">{!d.github.synced ? t("wrap.notSynced") : d.github.events ? counted(d.github.events, EVENTS, AR_EVENTS) : NO}</span>
      </div>
      <div className="p-hero">
        <b className="p-num">{d.github.synced ? <Count to={d.github.commits} /> : "-"}</b>
        <span>{t("wrap.commitsPushed")}</span>
        <em>{d.github.top_repos[0] ? tf("wrap.mostIn", { name: d.github.top_repos[0].name }) : ""}</em>
      </div>
      <p className="p-lede">
        {d.github.synced
          ? t("wrap.githubNote")
          : t("wrap.githubNotSynced")}
      </p>
      {d.github.top_repos.length > 0 && (
        <div style={{ marginTop: 14 }}>
          <Rank rows={d.github.top_repos.map((r) => ({ name: r.name, value: r.value }))} fmt={(v) => counted(v, COMMITS, AR_COMMITS)} />
        </div>
      )}
      {d.github.languages.length > 0 && (
        <div className="p-kvrow" style={{ borderBottom: 0, marginTop: 8 }}>
          <div className="p-kv">
            <span className="k">{t("wrap.languages")}</span>
            <i className="lead" />
            <span className="v" style={{ fontSize: 12 }}>{d.github.languages.slice(0, 4).map((l) => l.name).join(" · ")}</span>
          </div>
        </div>
      )}
    </section>
  );

  return (
    <Paper view="wrapped" go={go}>
      {/* ---------- cover ---------- */}
      <div className="p-mast" style={{ paddingBottom: 0 }}>
        <div>
          <span className="p-lb">Page 03 / Wrapped</span>
          <h1 className="p-cover-title">{lang === "ar" ? `${word}،` : `${word},`}<em>wrapped.</em></h1>
          <p className="p-ital" style={{ marginTop: 14 }}>{label}</p>
          <p className="p-lede" style={{ marginTop: 10, maxWidth: "46ch" }}>
            {t("wrap.measured")}
          </p>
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
            {t("wrap.noEstimate")}
          </p>
        </div>
      </div>

      <div style={{ padding: "0 30px" }}>
        <div className="p-cover-grid">
          {cells.map((c) => (
            <div key={c.k}>
              <span className="p-lb p-lb-2">{c.k}</span>
              <b className={c.v === NO ? "" : "p-num"} style={c.v === NO ? { fontSize: 17, fontFamily: '"Space Mono", "UW Arabic Text", monospace', letterSpacing: "0.06em", color: "var(--faint)" } : undefined}>
                {c.v === NO ? NO : <Count to={Number(c.v.replace(/,/g, ""))} />}
                {c.unit && c.v !== NO && <small>{c.unit}</small>}
              </b>
              <em>{c.note}</em>
            </div>
          ))}
        </div>

        <ol className="p-contents">
          {contents.map(([f, name, v]) => (
            <li key={f}>
              <span className="f">{f}</span>
              <span>{name}</span>
              <i className="lead" />
              <span className="v p-num">{v}</span>
            </li>
          ))}
        </ol>
      </div>

      <div className="p-cols" style={{ marginTop: 34 }}>
        {secScreen}
        {secListening}
      </div>

      <div className="p-cols" style={{ marginTop: 6 }}>
        {secWatching}
        {secCommitting}
      </div>

      <section className="p-sec p-wide">
        <div className="p-sechead">
          <span className="p-lb">05 / {t("wrap.ledger")}</span>
          <span className="p-lb p-lb-2">{label}</span>
        </div>
        <table className="p-ledger">
          <thead>
            <tr>
              <th>Source</th>
              <th>In this period</th>
              <th>Detail</th>
              <th>State</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td>{t("wrap.screen")}</td>
              <td className="n">{d.screen.seconds > 0 ? hm(d.screen.seconds) : <span className="none">{NO}</span>}</td>
              <td>{d.screen.top_apps[0] ? `${d.screen.top_apps[0].name}, ${hm(d.screen.top_apps[0].value)}` : "-"}</td>
              <td className="none">{d.screen.seconds > 0 ? t("wrap.measuredState") : t("wrap.noSamples")}</td>
            </tr>
            <tr>
              <td>{t("wrap.listening")}</td>
              <td className="n">{d.spotify.ms > 0 ? `${fmtN(d.spotify.ms / 60000)} ${t("wrap.min")}` : <span className="none">{NO}</span>}</td>
              <td>{d.spotify.top_artists[0] ? d.spotify.top_artists[0].name : "-"}</td>
              <td className="none">{d.spotify.ms > 0 ? counted(d.spotify.plays, PLAYS, AR_PLAYS) : t("wrap.noPlays")}</td>
            </tr>
            <tr>
              <td>{t("wrap.watching")}</td>
              <td className="n">{d.youtube.videos > 0 ? counted(d.youtube.videos, VIDEOS, AR_VIDEOS) : <span className="none">{NO}</span>}</td>
              <td>{d.youtube.top_channels[0] ? d.youtube.top_channels[0].name : "-"}</td>
              <td className="none">{d.youtube.videos > 0 ? t("wrap.counted") : t("wrap.noHistory")}</td>
            </tr>
            <tr>
              <td>{t("wrap.committing")}</td>
              <td className="n">{d.github.synced ? counted(d.github.commits, COMMITS, AR_COMMITS) : <span className="none">{NO}</span>}</td>
              <td>{d.github.top_repos[0] ? d.github.top_repos[0].name : "-"}</td>
              <td className="none">{d.github.synced ? t("wrap.synced") : t("wrap.notSynced")}</td>
            </tr>
            <tr>
              <td>{t("wrap.apps")}</td>
              <td className="n">{d.screen.top_apps.length > 0 ? counted(d.screen.top_apps.length, APPS, AR_APPS) : <span className="none">{NO}</span>}</td>
              <td>{t("wrap.websites")}</td>
              <td className="none">{t("wrap.measuredState")}</td>
            </tr>
          </tbody>
        </table>

        {missing.length > 0 && (
          <div className="p-gap">
            <b>{tf("wrap.missing", { n: missing.length })}</b> {missing.join("; ")}. {t("wrap.missingTail")}
          </div>
        )}
      </section>

      <div className="p-foot">
        <p><span className="p-lb">Screen time</span>{t("wrap.footScreen")}</p>
        <p><span className="p-lb">Listening</span>{t("wrap.footListening")}</p>
        <p><span className="p-lb">Watching</span>{t("wrap.footWatching")}</p>
        <p><span className="p-lb">Committing</span>{t("wrap.footCommitting")}</p>
        <p><span className="p-lb">Rows in database</span>{tf("wrap.rowsLine", { s: counted(d.db.samples, ["sample", "samples"], ["عينة واحدة", "عينتين", "عينات", "عينة"]), c: counted(d.db.github_commits, COMMITS, AR_COMMITS), p: counted(d.db.spotify_plays, PLAYS, AR_PLAYS), v: counted(d.db.youtube_watches, VIDEOS, AR_VIDEOS) })}</p>
        <p><span className="p-lb">Not available from these sources</span>{t("wrap.notAvailableTail")}</p>
      </div>

      <Wordmark />
    </Paper>
  );
}
