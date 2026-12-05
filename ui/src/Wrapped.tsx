import { useMemo } from "react";
import type { Recap, Scope } from "./types";
import { Count, MonthStepper, Paper, Wordmark, dur, fmtN, hm, monthName, plural } from "./Print";

/** Wrapped is a printed report, not a deck: one sheet you read top to bottom,
 *  with a cover, numbered sections, a ledger of the four sources and a colophon.
 *  The rule from the Stats page holds here too: a source with nothing in the
 *  period prints "no data" in words, never a zero. */

const TABS: [Scope, string][] = [["week", "This week"], ["lastweek", "Last week"], ["month", "Month"], ["year", "This year"]];
const WORD: Record<Scope, string> = { week: "This week", lastweek: "Last week", month: "This month", year: "This year" };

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
  const d = data;
  const label = d?.label ?? "loading";
  const word = scope === "month" ? monthName(month) : WORD[scope];
  const short = word.toLowerCase();

  const missing = useMemo(() => {
    if (!d) return [] as string[];
    const m: string[] = [];
    if (!(d.screen.seconds > 0)) m.push("screen time: no tracker samples in this period");
    if (!(d.spotify.ms > 0)) m.push("listening: no plays in this period");
    if (!(d.youtube.videos > 0)) m.push("watching: no watch history in this period");
    if (!d.github.synced) m.push("committing: GitHub is not synced yet");
    else if (!(d.github.commits > 0)) m.push("committing: no commits in this period");
    return m;
  }, [d]);

  const cells: { k: string; v: string; unit?: string; note: string }[] = d
    ? [
        { k: "Screen time", v: d.screen.seconds > 0 ? dur(d.screen.seconds * 1000).big : "no data", unit: d.screen.seconds > 0 ? dur(d.screen.seconds * 1000).small : "", note: d.screen.top_apps.length ? `${d.screen.top_apps.length} apps` : "no apps" },
        { k: "Listening", v: d.spotify.ms > 0 ? dur(d.spotify.ms).big : "no data", unit: d.spotify.ms > 0 ? dur(d.spotify.ms).small : "", note: d.spotify.plays ? plural(d.spotify.plays, "play") : "no plays" },
        { k: "Watching", v: d.youtube.videos > 0 ? fmtN(d.youtube.videos) : "no data", note: d.youtube.top_channels.length ? `${d.youtube.top_channels.length} channels` : "no history" },
        { k: "Committing", v: d.github.synced ? fmtN(d.github.commits) : "no data", note: d.github.synced ? plural(d.github.events, "event") : "not synced" },
      ]
    : [];

  const contents: [string, string, string][] = d
    ? [
        ["01", "Screen time", d.screen.seconds > 0 ? hm(d.screen.seconds) : "no data"],
        ["02", "Listening", d.spotify.ms > 0 ? `${fmtN(d.spotify.ms / 60000)} min` : "no data"],
        ["03", "Watching", d.youtube.videos > 0 ? plural(d.youtube.videos, "video") : "no data"],
        ["04", "Committing", d.github.synced ? plural(d.github.commits, "commit") : "no data"],
        ["05", "The ledger", `${4 - missing.length} of 4 sources`],
      ]
    : [];

  if (!d) {
    return (
      <Paper view="wrapped" go={go}>
        <div className="p-mast">
          <div>
            <span className="p-lb">Page 03 / Wrapped</span>
            <h1 className="p-cover-title">{word},<em>wrapped.</em></h1>
            <p className="p-ital">{err || "Reading the record…"}</p>
          </div>
        </div>
        <Wordmark />
      </Paper>
    );
  }

  const secScreen = (
    <section className="p-sec">
      <div className="p-sechead">
        <span className="p-lb">01 / Screen time</span>
        <span className="p-lb p-lb-2">{label}</span>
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
        <span>with the tracker running</span>
      </div>
      <p className="p-lede p-drop">
        {d.screen.seconds > 0
          ? `You spent ${hm(d.screen.seconds)} in front of this screen during ${short}${d.screen.top_apps[0] ? `, and ${d.screen.top_apps[0].name} took the largest share of it at ${hm(d.screen.top_apps[0].value)}` : ""}. The tracker samples the active window; a gap longer than thirty seconds is not counted, so this is a floor on the time, never a ceiling.`
          : `The tracker recorded nothing in ${short}. That is a gap in the record, not a quiet period: no samples came in, so there is nothing to print here.`}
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
        <span>of listening</span>
      </div>
      {d.spotify.top_artists[0] ? (
        <>
          <div className="p-quote">
            <q>{d.spotify.top_artists[0].name}</q>
            <span className="p-lb">Your most played, {fmtN(d.spotify.top_artists[0].value / 60000)} minutes together</span>
          </div>
          {d.spotify.top_artists.length > 1 && (
            <div style={{ marginTop: 6 }}>
              <Rank rows={d.spotify.top_artists.slice(1).map((a) => ({ name: a.name, value: a.value }))} fmt={(v) => hm(v / 1000)} limit={4} />
            </div>
          )}
          {d.spotify.top_tracks.length > 0 && (
            <div style={{ marginTop: 18 }}>
              <div className="p-lb p-lb-2" style={{ marginBottom: 6 }}>Most played tracks</div>
              {d.spotify.top_tracks.slice(0, 5).map((t, i) => (
                <div className="p-kv" key={t.name + t.artist} style={{ ["--i" as string]: i }}>
                  <span className="k" style={{ textTransform: "none", letterSpacing: "0.01em", fontFamily: '"Space Grotesk", system-ui, sans-serif', fontSize: 12.5, color: "var(--ink)" }}>
                    {t.name}<span style={{ color: "var(--faint)", fontSize: 11, marginLeft: 7 }}>{t.artist}</span>
                  </span>
                  <i className="lead" />
                  <span className="v p-num" style={{ fontSize: 13 }}>{t.value}<small>plays</small></span>
                </div>
              ))}
            </div>
          )}
        </>
      ) : (
        <p className="p-lede">
          Nothing played in this period. Import your Spotify export on the Data page, or let the tracker catch songs as they play.
        </p>
      )}
    </section>
  );

  const secWatching = (
    <section className="p-sec">
      <div className="p-sechead">
        <span className="p-lb">03 / Watching</span>
        <span className="p-lb p-lb-2">{d.youtube.videos > 0 ? plural(d.youtube.videos, "video") : "nothing"}</span>
      </div>
      <div className="p-hero">
        <b className="p-num">{d.youtube.videos > 0 ? <Count to={d.youtube.videos} /> : "-"}</b>
        <span>videos watched</span>
        <em>{d.youtube.top_channels[0] ? `most from ${d.youtube.top_channels[0].name}` : ""}</em>
      </div>
      <p className="p-lede">
        {d.youtube.videos > 0
          ? "Counted from your YouTube watch history and from videos the tracker caught live. Videos are counted; minutes are not shown, because neither source reports watch time."
          : "No watch history for this period. Import your Takeout on the Data page and this section fills in."}
      </p>
      {d.youtube.top_channels.length > 0 && (
        <div style={{ marginTop: 14 }}>
          <Rank rows={d.youtube.top_channels.map((c) => ({ name: c.name, value: c.value }))} fmt={(v) => plural(v, "video")} />
        </div>
      )}
      {d.youtube.recent.length > 0 && (
        <div style={{ marginTop: 18 }}>
          <div className="p-lb" style={{ letterSpacing: "0.12em" }}>Recently watched</div>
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
        <span className="p-lb">04 / Committing</span>
        <span className="p-lb p-lb-2">{!d.github.synced ? "not synced" : d.github.events ? plural(d.github.events, "event") : "no events"}</span>
      </div>
      <div className="p-hero">
        <b className="p-num">{d.github.synced ? <Count to={d.github.commits} /> : "-"}</b>
        <span>commits pushed</span>
        <em>{d.github.top_repos[0] ? `most in ${d.github.top_repos[0].name}` : ""}</em>
      </div>
      <p className="p-lede">
        {d.github.synced
          ? "From the GitHub API: commits in the repositories you pushed to most recently. The language list covers every synced repo, not only this period."
          : "GitHub is not synced yet. Add your username on the Data page; a token is optional and only raises the API limit."}
      </p>
      {d.github.top_repos.length > 0 && (
        <div style={{ marginTop: 14 }}>
          <Rank rows={d.github.top_repos.map((r) => ({ name: r.name, value: r.value }))} fmt={(v) => plural(v, "commit")} />
        </div>
      )}
      {d.github.languages.length > 0 && (
        <div className="p-kvrow" style={{ borderBottom: 0, marginTop: 8 }}>
          <div className="p-kv">
            <span className="k">Languages</span>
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
          <h1 className="p-cover-title">{word},<em>wrapped.</em></h1>
          <p className="p-ital" style={{ marginTop: 14 }}>{label}</p>
          <p className="p-lede" style={{ marginTop: 10, maxWidth: "46ch" }}>
            Four sources, printed on one sheet. Every figure was measured on this PC or imported from your own export, and where the
            record is empty this report says so instead of printing a zero.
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
            The cover prints the four totals; the sections print what is behind them; the ledger prints what each source can and cannot
            answer. Nothing is estimated and nothing is scaled up to look fuller than it is.
          </p>
        </div>
      </div>

      <div style={{ padding: "0 30px" }}>
        <div className="p-cover-grid">
          {cells.map((c) => (
            <div key={c.k}>
              <span className="p-lb p-lb-2">{c.k}</span>
              <b className={c.v === "no data" ? "" : "p-num"} style={c.v === "no data" ? { fontSize: 17, fontFamily: '"Space Mono", monospace', letterSpacing: "0.06em", color: "var(--faint)" } : undefined}>
                {c.v === "no data" ? "no data" : <Count to={Number(c.v.replace(/,/g, ""))} />}
                {c.unit && c.v !== "no data" && <small>{c.unit}</small>}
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
          <span className="p-lb">05 / The ledger</span>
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
              <td>Screen time</td>
              <td className="n">{d.screen.seconds > 0 ? hm(d.screen.seconds) : <span className="none">no data</span>}</td>
              <td>{d.screen.top_apps[0] ? `${d.screen.top_apps[0].name}, ${hm(d.screen.top_apps[0].value)}` : "-"}</td>
              <td className="none">{d.screen.seconds > 0 ? "measured" : "no samples"}</td>
            </tr>
            <tr>
              <td>Listening</td>
              <td className="n">{d.spotify.ms > 0 ? `${fmtN(d.spotify.ms / 60000)} min` : <span className="none">no data</span>}</td>
              <td>{d.spotify.top_artists[0] ? d.spotify.top_artists[0].name : "-"}</td>
              <td className="none">{d.spotify.ms > 0 ? plural(d.spotify.plays, "play") : "no plays"}</td>
            </tr>
            <tr>
              <td>Watching</td>
              <td className="n">{d.youtube.videos > 0 ? plural(d.youtube.videos, "video") : <span className="none">no data</span>}</td>
              <td>{d.youtube.top_channels[0] ? d.youtube.top_channels[0].name : "-"}</td>
              <td className="none">{d.youtube.videos > 0 ? "counted" : "no history"}</td>
            </tr>
            <tr>
              <td>Committing</td>
              <td className="n">{d.github.synced ? plural(d.github.commits, "commit") : <span className="none">no data</span>}</td>
              <td>{d.github.top_repos[0] ? d.github.top_repos[0].name : "-"}</td>
              <td className="none">{d.github.synced ? "synced" : "not synced"}</td>
            </tr>
            <tr>
              <td>Apps</td>
              <td className="n">{d.screen.top_apps.length > 0 ? `${d.screen.top_apps.length} apps` : <span className="none">no data</span>}</td>
              <td>Websites are counted alongside apps by the browser extension</td>
              <td className="none">measured</td>
            </tr>
          </tbody>
        </table>

        {missing.length > 0 && (
          <div className="p-gap">
            <b>Missing from this report, {missing.length} of 4 sources.</b> {missing.join("; ")}. A missing source prints no number at
            all rather than a zero, because nothing was recorded and zero would be a claim.
          </div>
        )}
      </section>

      <div className="p-foot">
        <p><span className="p-lb">Screen time</span>Tracker samples of the active window. Gaps over 30 seconds are not counted; the desktop app stops recording after 5 minutes without input.</p>
        <p><span className="p-lb">Listening</span>Spotify export plus songs the tracker caught on this PC. Plays under 30 seconds count as skips and are left out.</p>
        <p><span className="p-lb">Watching</span>YouTube history and live captures. Videos counted; no watch time, because neither source reports it.</p>
        <p><span className="p-lb">Committing</span>GitHub API, the repos you pushed to recently. Languages cover all synced repos, not this period.</p>
        <p><span className="p-lb">Rows in database</span>{fmtN(d.db.samples)} samples · {fmtN(d.db.github_commits)} commits · {fmtN(d.db.spotify_plays)} plays · {fmtN(d.db.youtube_watches)} videos</p>
        <p><span className="p-lb">Not available from these sources</span>Watch time on YouTube, app time before tracking started, and anything done on a device other than this PC.</p>
      </div>

      <Wordmark />
    </Paper>
  );
}
