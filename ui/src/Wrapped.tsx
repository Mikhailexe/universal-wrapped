import { useEffect, useMemo, useRef, useState } from "react";
import type { Recap, Scope } from "./types";
import "./wrapped.css";

const fmtN = (n: number) => Math.round(n).toLocaleString("en-US");
const plural = (n: number, w: string) => `${fmtN(n)} ${w}${n === 1 ? "" : "s"}`;
const hm = (secs: number) => {
  const h = Math.floor(secs / 3600), m = Math.round((secs % 3600) / 60);
  return h > 0 ? `${h}h ${m}m` : `${m}m`;
};

const STATIC = location.hash.includes("static"); // for screenshots/tests: no animation

/** Counts from 0 to `to` over ~1.3 s (ease-out). Restarts when `to` changes. */
function useCountUp(to: number): number {
  const [v, setV] = useState(STATIC ? to : 0);
  useEffect(() => {
    if (STATIC) { setV(to); return; }
    let raf = 0;
    const t0 = performance.now();
    const step = (t: number) => {
      const p = Math.min(1, (t - t0) / 1300);
      setV(to * (1 - Math.pow(1 - p, 3)));
      if (p < 1) raf = requestAnimationFrame(step);
    };
    setV(0);
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [to]);
  return v;
}

function Big({ value, unit }: { value: number; unit?: string }) {
  const v = useCountUp(value);
  return (
    <div className="w-big">
      {fmtN(v)}
      {unit && <span className="w-unit">{Math.round(value) === 1 && unit.endsWith("s") ? unit.slice(0, -1) : unit}</span>}
    </div>
  );
}

interface Slide {
  key: string;
  theme: string;
  body: React.ReactNode;
}

function Note({ children }: { children: React.ReactNode }) {
  return <p className="w-note">{children}</p>;
}

function RankList({ rows, start = 1 }: { rows: { name: string; right: string }[]; start?: number }) {
  return (
    <ol className="w-rank">
      {rows.map((r, i) => (
        <li key={r.name} style={{ animationDelay: `${0.15 * i + 0.2}s` }}>
          <span className="w-pos">{i + start}</span>
          <span className="w-rname">{r.name}</span>
          <span className="w-rval">{r.right}</span>
        </li>
      ))}
    </ol>
  );
}

function buildSlides(d: Recap): Slide[] {
  const s: Slide[] = [];
  const missing: string[] = [];
  s.push({
    key: "intro",
    theme: "t-intro",
    body: (
      <>
        <p className="w-kicker">Universal Wrapped</p>
        <h1 className="w-title">Your {d.label.split(" ")[0].toLowerCase()}, wrapped.</h1>
        <p className="w-sub">{d.label}</p>
        <p className="w-hint">Tap, press an arrow key, or swipe</p>
      </>
    ),
  });

  if (d.screen.seconds > 0) {
    s.push({
      key: "screen",
      theme: "t-screen",
      body: (
        <>
          <p className="w-kicker">You spent</p>
          {d.screen.seconds >= 3600 ? (
            <Big value={d.screen.seconds / 3600} unit=" hours" />
          ) : (
            <Big value={d.screen.seconds / 60} unit=" minutes" />
          )}
          <p className="w-sub">with the tracker running ({hm(d.screen.seconds)})</p>
          <Note>Measured by the tracker: it samples your active window, and gaps longer than 30 seconds are not counted. Time while the tracker was off is missing. The desktop app stops recording after 5 minutes without keyboard or mouse input; data from before that update has no such rule.</Note>
        </>
      ),
    });
  } else missing.push("Screen time (no tracker samples in this period)");

  if (d.screen.top_apps.length) {
    s.push({
      key: "apps",
      theme: "t-apps",
      body: (
        <>
          <p className="w-kicker">Your top apps</p>
          <RankList rows={d.screen.top_apps.slice(0, 5).map((a) => ({ name: a.name, right: hm(a.value) }))} />
        </>
      ),
    });
  }

  if (d.spotify.ms > 0) {
    s.push({
      key: "sp-min",
      theme: "t-spotify",
      body: (
        <>
          <p className="w-kicker">You listened for</p>
          <Big value={d.spotify.ms / 60000} unit=" minutes" />
          <p className="w-sub">across {plural(d.spotify.plays, "play")}</p>
          <Note>Counted from your Spotify export and from songs the tracker recorded on this PC. Plays under 30 seconds count as skips and are left out.</Note>
        </>
      ),
    });
    if (d.spotify.top_artists.length) {
      const a = d.spotify.top_artists[0];
      s.push({
        key: "sp-artist",
        theme: "t-artist",
        body: (
          <>
            <p className="w-kicker">Your top artist</p>
            <h1 className="w-title w-pop">{a.name}</h1>
            <p className="w-sub">{fmtN(a.value / 60000)} minutes together</p>
            {d.spotify.top_artists.length > 1 && (
              <RankList start={2} rows={d.spotify.top_artists.slice(1, 5).map((x) => ({ name: x.name, right: `${fmtN(x.value / 60000)} min` }))} />
            )}
          </>
        ),
      });
    }
    if (d.spotify.top_tracks.length) {
      const t = d.spotify.top_tracks[0];
      s.push({
        key: "sp-track",
        theme: "t-track",
        body: (
          <>
            <p className="w-kicker">Your top track</p>
            <h1 className="w-title w-pop">{t.name}</h1>
            <p className="w-sub">{t.artist} · played {plural(t.value, "time")}</p>
            {d.spotify.top_tracks.length > 1 && (
              <RankList start={2} rows={d.spotify.top_tracks.slice(1, 5).map((x) => ({ name: `${x.name} - ${x.artist}`, right: `${x.value}x` }))} />
            )}
          </>
        ),
      });
    }
  } else missing.push("Spotify (no plays in this period; import your export)");

  if (d.youtube.videos > 0) {
    s.push({
      key: "yt",
      theme: "t-youtube",
      body: (
        <>
          <p className="w-kicker">You watched</p>
          <Big value={d.youtube.videos} unit=" videos" />
          {d.youtube.top_channels.length > 0 && (
            <RankList rows={d.youtube.top_channels.slice(0, 5).map((c) => ({ name: c.name, right: plural(c.value, "video") }))} />
          )}
          <Note>Counted from your YouTube watch history and from videos the tracker caught live. No watch time is shown, because neither source reports it.</Note>
        </>
      ),
    });
  } else missing.push("YouTube (no watch history in this period; import your Takeout)");

  if (d.github.synced && d.github.commits > 0) {
    s.push({
      key: "gh",
      theme: "t-github",
      body: (
        <>
          <p className="w-kicker">You shipped</p>
          <Big value={d.github.commits} unit={d.github.commits === 1 ? " commit" : " commits"} />
          {d.github.top_repos.length > 0 && <p className="w-sub">Most in {d.github.top_repos[0].name}</p>}
          {d.github.languages.length > 0 && (
            <p className="w-sub">Languages across your repos: {d.github.languages.slice(0, 3).map((l) => l.name).join(", ")}</p>
          )}
          <Note>From the GitHub API (commits in the repos you pushed to recently). The language list covers all synced repos, not just this period.</Note>
        </>
      ),
    });
  } else if (!d.github.synced) missing.push("GitHub (not synced yet)");
  else missing.push("GitHub (no commits in this period)");

  const lines: [string, string][] = [];
  if (d.screen.seconds > 0) lines.push(["Screen time", hm(d.screen.seconds)]);
  if (d.spotify.ms > 0) lines.push(["Listening", `${fmtN(d.spotify.ms / 60000)} min`]);
  if (d.youtube.videos > 0) lines.push(["YouTube", plural(d.youtube.videos, "video")]);
  if (d.github.synced && d.github.commits > 0) lines.push(["GitHub", plural(d.github.commits, "commit")]);
  s.push({
    key: "end",
    theme: "t-end",
    body: (
      <>
        <p className="w-kicker">That was your</p>
        <h1 className="w-title">{d.label.split(" (")[0]}</h1>
        {lines.length > 0 ? (
          <ul className="w-sum">
            {lines.map(([k, v]) => (
              <li key={k}><span>{k}</span><b>{v}</b></li>
            ))}
          </ul>
        ) : (
          <p className="w-sub">No data in this period yet.</p>
        )}
        {missing.length > 0 && (
          <Note>No data, so no slide: {missing.join("; ")}.</Note>
        )}
      </>
    ),
  });
  return s;
}

interface Props {
  data: Recap | null;
  err: string;
  scope: Scope;
  setScope: (s: Scope) => void;
  tabs: [Scope, string][];
  onDashboard: () => void;
  onStats: () => void;
}

export default function Wrapped({ data, err, scope, setScope, tabs, onDashboard, onStats }: Props) {
  const slides = useMemo(() => (data ? buildSlides(data) : []), [data]);
  const [i, setI] = useState(() => Number(/slide=(\d+)/.exec(location.hash)?.[1] ?? 0));
  const touchX = useRef<number | null>(null);
  const [dir, setDir] = useState(1);


  const go = (d: number) => { setDir(d); setI((x) => Math.max(0, Math.min(slides.length - 1, x + d))); };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Let focused buttons and inputs handle Enter/Space themselves.
      if ((e.target as HTMLElement | null)?.closest?.("button, a, input, textarea, select")) {
        if (e.key === "Escape") onDashboard();
        return;
      }
      if (e.key === "ArrowRight" || e.key === " " || e.key === "Enter") { e.preventDefault(); go(1); }
      else if (e.key === "ArrowLeft") go(-1);
      else if (e.key === "Escape") onDashboard();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  if (err) return <div className="w-stage t-intro"><div className="w-slide"><p className="w-sub">{err}</p></div></div>;
  if (!data) return <div className="w-stage t-intro"><div className="w-slide"><p className="w-sub">Loading...</p></div></div>;

  const slide = slides[Math.min(i, slides.length - 1)];
  return (
    <div
      className={`w-stage ${slide.theme}${STATIC ? " w-static" : ""}`}
      onTouchStart={(e) => { touchX.current = e.touches[0].clientX; }}
      onTouchEnd={(e) => {
        if (touchX.current === null) return;
        const dx = e.changedTouches[0].clientX - touchX.current;
        touchX.current = null;
        if (Math.abs(dx) > 40) go(dx < 0 ? 1 : -1);
      }}
    >
      <div className="w-progress">
        {slides.map((sl, n) => (
          <i key={sl.key} className={n < i ? "done" : n === i ? "cur" : ""} onClick={() => { setDir(n >= i ? 1 : -1); setI(n); }} />
        ))}
      </div>
      <div className="w-top">
        <div className="w-periods">
          {tabs.map(([s, label]) => (
            <button key={s} className={s === scope ? "on" : ""} onClick={() => { setScope(s); setI(0); }}>{label}</button>
          ))}
        </div>
        <div><button className="w-dash" onClick={onStats}>Stats</button><button className="w-dash" onClick={onDashboard}>Dashboard</button></div>
      </div>
      <div className="w-zone w-left" onClick={() => go(-1)} />
      <div className="w-zone w-right" onClick={() => go(1)} />
      <div className="w-slide" key={`${scope}-${slide.key}`} style={{ ["--dir" as string]: dir }}>{slide.body}</div>
      <div className="w-foot">{data.label} · measured, not estimated</div>
      <div className="w-count">{i + 1} / {slides.length}</div>
    </div>
  );
}
