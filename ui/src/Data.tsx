import { useEffect, useRef, useState } from "react";
import { Paper, Wordmark, fmtN, durText } from "./Print";
import { t, tf, label, type Key } from "./i18n";

type Msg = { ok: boolean; text: string } | null;
type Info = Record<string, number | string> | null;
type GhLive = { mode: string; refresh_minutes: number; last_ok_s_ago: number | null; error: string; busy: boolean; token_stored?: boolean; token_state?: string; token_error?: string | null };

function ago(s: number): string {
  if (s < 60) return `${s} s ago`;
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  return `${Math.round(s / 3600)} h ago`;
}

async function post(url: string, body: BodyInit, ctype?: string): Promise<{ ok: boolean; text: string }> {
  try {
    const headers: Record<string, string> = { "X-Wrapped": "1" };
    if (ctype) headers["Content-Type"] = ctype;
    const r = await fetch(url, { method: "POST", headers, body });
    const j = await r.json();
    return j.ok ? { ok: true, text: j.message } : { ok: false, text: j.error || "Failed" };
  } catch (e) {
    return { ok: false, text: `Failed: ${(e as Error).message}` };
  }
}

function Note({ m }: { m: Msg }) {
  if (!m) return null;
  return <div className={`p-msg${m.ok ? "" : " bad"}`}>{m.text}</div>;
}

/** One import, printed as a plate: what it takes, a hairline button, the outcome. */
function FileCard({ title, hint, accept, kind, onDone }: { title: string; hint: string; accept: string; kind: string; onDone: () => void }) {
  const ref = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<Msg>(null);
  /* A big export is not instant, and a button that only says "importing" gives no way to tell a
     slow file from a stuck one. The server reports which step it is on and how many rows are in. */
  const [prog, setProg] = useState<{ active: boolean; phase: string; done: number; total: number } | null>(null);
  useEffect(() => {
    if (!busy) { setProg(null); return; }
    let alive = true;
    const tick = () =>
      fetch("/api/import-progress")
        .then((r) => r.json())
        .then((d) => { if (alive) setProg(d); })
        .catch(() => {});
    tick();
    const h = setInterval(tick, 700);
    return () => { alive = false; clearInterval(h); };
  }, [busy]);
  const pick = async (f: File | undefined) => {
    if (!f) return;
    setBusy(true);
    setMsg(null);
    const r = await post(`/api/import?kind=${kind}&name=${encodeURIComponent(f.name)}`, f);
    setMsg(r);
    setBusy(false);
    if (ref.current) ref.current.value = "";
    if (r.ok) onDone();
  };
  return (
    <section className="p-plate">
      <h3>{title}</h3>
      <p>{hint}</p>
      <input ref={ref} type="file" accept={accept} hidden onChange={(e) => pick(e.target.files?.[0])} />
      <button className="p-btn" disabled={busy} onClick={() => ref.current?.click()}>
        {busy ? t("data.importingLong") : t("data.chooseFile")}
      </button>
      {busy && prog?.active ? (
        <p className="p-note">
          {prog.total > 0 ? tf("data.importRows", { done: fmtN(prog.done), total: fmtN(prog.total) }) : t("data.importReading")}
        </p>
      ) : null}
      <Note m={msg} />
    </section>
  );
}

const day = (ts: number) =>
  ts ? new Date(ts * 1000).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" }) : "-";

type AwState = {
  status: { connected: boolean; error?: string; version?: string; window_buckets: string[]; afk_buckets: string[] };
  imported: { rows: number; from: number; to: number };
};

function ActivityWatch({ onDone }: { onDone: () => void }) {
  const [d, setD] = useState<AwState | null>(null);
  const [msg, setMsg] = useState<Msg>(null);
  const [busy, setBusy] = useState(false);
  const load = () =>
    fetch("/api/activitywatch")
      .then((r) => r.json())
      .then((j: AwState) => setD(j))
      .catch(() => setD(null));
  useEffect(() => {
    load();
  }, []);
  const run = async () => {
    setBusy(true);
    const r = await post("/api/activitywatch/import", JSON.stringify({ days: 30 }), "application/json");
    setBusy(false);
    setMsg({ ok: r.ok, text: r.text });
    load();
    onDone();
  };
  const st = d?.status;
  const im = d?.imported;
  return (
    <div className="p-plate" style={{ marginTop: 14 }}>
      <h3>ActivityWatch</h3>
      <p>
        {t("data.awLede")}
      </p>
      <div className="p-kvrow">
        <div className="p-kv">
          <span className="k">{t("data.awLocal")}</span>
          <i className="lead" />
          <span className="v" style={{ fontSize: 12 }}>
            {st ? (st.connected ? (st.version ? tf("data.awAnsweringV", { v: st.version }) : t("data.awAnswering")) : t("data.awNotFound")) : "-"}
          </span>
        </div>
      </div>
      {st && !st.connected && (
        <div className="note">
          {st.error ? `${label(st.error)}. ` : t("data.awNothingOnPort")}
          {t("data.awExplain")}
        </div>
      )}
      {im && im.rows > 0 && (
        <div className="p-kvrow">
          <div className="p-kv">
            <span className="k">{t("data.imported")}</span>
            <i className="lead" />
            <span className="v p-num" style={{ fontSize: 14 }}>{fmtN(im.rows)}</span>
          </div>
          <div className="note">
            {tf("data.windowChanges", { from: day(im.from), to: day(im.to) })}
          </div>
        </div>
      )}
      <div className="p-formrow">
        <button className="p-btn" disabled={busy || !st?.connected} onClick={run}>
          {busy ? t("data.importing") : t("data.importLast30")}
        </button>
      </div>
      <Note m={msg} />
    </div>
  );
}

type AppRow = { key: string; name: string; auto: string; secs: number; renamed: boolean };
type AppData = { apps: AppRow[]; total_secs: number; distinct: number };

function AppNames() {
  const [d, setD] = useState<AppData | null>(null);
  const load = () =>
    fetch("/api/apps")
      .then((r) => r.json())
      .then((j: AppData) => setD(j))
      .catch(() => setD(null));
  useEffect(() => {
    load();
  }, []);
  const rename = async (key: string, name: string) => {
    await post("/api/app-names", JSON.stringify({ app: key, name }), "application/json");
    load();
  };
  const apps = d?.apps ?? [];
  return (
    <section className="p-sec p-wide">
      <div className="p-sechead">
        <span className="p-lb">{t("data.appNamesHead")}</span>
        <span className="p-lb p-lb-2">{d ? tf("data.appsIn30", { n: d.distinct }) : ""}</span>
      </div>
      <p className="p-lede" style={{ marginTop: 0 }}>
        {t("data.appNamesLede")}
      </p>
      {d && apps.length === 0 && (
        <div className="p-gap">
          <b>{t("data.noAppsYet")}</b> {t("data.noAppsBody")}
        </div>
      )}
      {apps.map((a, i) => (
        <div className="p-listrow" key={a.key}>
          <span className="p-num" style={{ width: 26, fontSize: 11, color: "var(--faint)" }}>{String(i + 1).padStart(2, "0")}</span>
          <div className="nm">
            <input
              className="p-in"
              style={{ fontSize: 13.5, padding: "3px 0", borderBottom: "1px dotted var(--l3)" }}
              defaultValue={a.name}
              onBlur={(e) => {
                const v = e.target.value.trim();
                if (v && v !== a.name) rename(a.key, v);
              }}
            />
            <span className="s">
              {a.key} · {durText(a.secs * 1000)}
              {a.renamed ? tf("data.yourName", { auto: a.auto }) : ""}
            </span>
          </div>
          {a.renamed && (
            <button className="p-btn p-btn-sm" onClick={() => rename(a.key, "")} title={t("data.resetTitle")}>
              {t("data.reset")}
            </button>
          )}
        </div>
      ))}
      <MediaProbe />
    </section>
  );
}

/** What the Windows media session reports, line by line. Read-only: it exists so a browser that
 *  plays something but reports nothing can be told apart from one that reports the wrong thing. */
function MediaProbe() {
  const [lines, setLines] = useState<string[]>([]);
  const [err, setErr] = useState("");
  const load = () =>
    fetch("/api/media")
      .then((r) => r.json())
      .then((d) => { setLines(d.lines ?? []); setErr(d.error ?? ""); })
      .catch((e: Error) => setErr(e.message));
  useEffect(() => { load(); }, []);
  return (
    <div className="p-note">
      <b>{t("data.mediaSession")}</b> {t("data.mediaLede")}{" "}
      <button className="p-btn p-btn-sm" onClick={load}>{t("data.readAgain")}</button>
      {err && <p className="p-empty">{err.indexOf("readable on Windows") >= 0 ? t("data.mediaWinOnly") : label(err)}</p>}
      {lines.map((l, i) => (
        <p key={i} className="p-mono" style={{ margin: "5px 0 0", fontSize: 10.5, lineHeight: 1.5, overflowWrap: "anywhere" }}>{label(l)}</p>
      ))}
    </div>
  );
}

type Site = { host: string; name: string; color: string; today_minutes: number; week_minutes: number; last_seen_s_ago: number | null; has_icon?: boolean; icon_at?: string | null };
type SiteData = { sites: Site[]; seen: { host: string; week_minutes: number }[]; extension_reports: number; port?: number };

function Sites() {
  const [d, setD] = useState<SiteData | null>(null);
  const retriedIcon = useRef(false);
  const load = () =>
    fetch("/api/sites")
      .then((r) => r.json())
      .then((j: SiteData) => {
        setD(j);
        // A newly added site fetches its icon in the background; look once more shortly after.
        if (!retriedIcon.current && (j.sites ?? []).some((s) => !s.has_icon)) {
          retriedIcon.current = true;
          setTimeout(load, 4000);
        }
      })
      .catch(() => setD(null));
  useEffect(() => {
    load();
    const t = setInterval(load, 20000);
    return () => clearInterval(t);
  }, []);
  const save = async (s: Site, patch: { name?: string; color?: string }) => {
    await post("/api/sites", JSON.stringify({ host: s.host, name: patch.name ?? s.name, color: patch.color ?? s.color }), "application/json");
    load();
  };
  /* Every reported site is tracked already. The list is where he takes one off the sheet, and this
     is where he puts it back: hiding keeps the visits and only stops the printing. */
  const restore = async (host: string) => {
    await post("/api/sites/show", JSON.stringify({ host }), "application/json");
    load();
  };
  const drop = async (host: string) => {
    await post("/api/sites/remove", JSON.stringify({ host }), "application/json");
    load();
  };
  const sites = d?.sites ?? [];
  const seen = d?.seen ?? [];
  return (
    <section className="p-sec p-wide">
      <div className="p-sechead">
        <span className="p-lb">{t("data.sitesHead")}</span>
        <span className="p-lb p-lb-2">{tf("data.sitesTracked", { n: sites.length })}{d ? tf("data.sitesReports", { n: d.extension_reports }) : ""}</span>
      </div>
      <p className="p-lede" style={{ marginTop: 0 }}>
        {t("data.sitesLede")}
      </p>
      <div className="p-gap">
        <b>{d && d.extension_reports > 0 ? t("data.extReporting") : t("data.extNothing")}</b> {t("data.extComesWithApp")}
        <div className="p-formrow" style={{ marginTop: 10 }}>
          <a className="p-btn p-btn-sm" href="/extension.zip" download>
            {t("data.extDownload")}
          </a>
        </div>
        <p style={{ margin: "10px 0 0" }}>{t("data.extHowTo")}</p>
        {d && d.port ? (
          <p style={{ margin: "6px 0 0" }}>{tf("data.extPort", { p: d.port })}</p>
        ) : null}
      </div>
      {sites.map((s) => (
        <div className="p-listrow" key={s.host}>
          <i className="p-swatch" style={{ background: s.color }} />
          <div className="nm">
            <input
              className="p-in"
              style={{ fontSize: 13.5, padding: "3px 0", borderBottom: "1px dotted var(--l3)" }}
              defaultValue={s.name}
              onBlur={(e) => {
                const v = e.target.value.trim();
                if (v && v !== s.name) save(s, { name: v });
              }}
            />
            <span className="s">{s.host} · {tf("data.siteMinutes", { today: s.today_minutes, week: s.week_minutes })}</span>
          </div>
          <input className="p-swatch-input" type="color" defaultValue={s.color} onChange={(e) => save(s, { color: e.target.value })} title={t("data.siteColour")} />
          <button className="p-btn p-btn-sm" onClick={() => drop(s.host)} title={t("data.hideTitle")}>{t("data.hide")}</button>
        </div>
      ))}
      {seen.length > 0 && (
        <>
          <div className="p-lb p-lb-2" style={{ marginTop: 16 }}>{t("data.hiddenHead")}</div>
          {seen.map((h) => (
            <div className="p-listrow" key={h.host}>
              <i className="p-swatch" style={{ border: "1px solid var(--l3)" }} />
              <div className="nm">
                <div className="t">{h.host}</div>
                <span className="s">{tf("data.weekMinutes", { week: h.week_minutes })}</span>
              </div>
              <button className="p-btn p-btn-sm" onClick={() => restore(h.host)}>{t("data.restore")}</button>
            </div>
          ))}
        </>
      )}
    </section>
  );
}

const SCOPE_KEY: Record<string, Key> = {
  all: "data.scopeAll",
  screen: "data.scopeScreen",
  spotify: "data.scopeSpotify",
  youtube: "data.scopeYoutube",
  github: "data.scopeGithub",
};

export default function DataView({ go }: { go: (v: "stats" | "dashboard" | "wrapped" | "data") => void }) {
  const [info, setInfo] = useState<Info>(null);
  const [gh, setGh] = useState<GhLive | null>(null);
  const [user, setUser] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<Msg>(null);
  /* A big export is not instant, and a button that only says "importing" gives no way to tell a
     slow file from a stuck one. The server reports which step it is on and how many rows are in. */
  const [prog, setProg] = useState<{ active: boolean; phase: string; done: number; total: number } | null>(null);
  useEffect(() => {
    if (!busy) { setProg(null); return; }
    let alive = true;
    const tick = () =>
      fetch("/api/import-progress")
        .then((r) => r.json())
        .then((d) => { if (alive) setProg(d); })
        .catch(() => {});
    tick();
    const h = setInterval(tick, 700);
    return () => { alive = false; clearInterval(h); };
  }, [busy]);
  const [scope, setScope] = useState("all");
  const [confirm, setConfirm] = useState("");
  const [importsToo, setImportsToo] = useState(true);
  const [delMsg, setDelMsg] = useState<Msg>(null);

  const refresh = () => {
    fetch("/api/info").then((r) => r.json()).then((d) => setInfo(d.db ?? null)).catch(() => setInfo(null));
  };
  useEffect(refresh, []);
  // GitHub refreshes itself while the app is open; this line says how and when it last worked.
  useEffect(() => {
    const load = () => fetch("/api/status").then((r) => r.json()).then((d) => setGh(d.github ?? null)).catch(() => setGh(null));
    load();
    const t = setInterval(load, 20000);
    return () => clearInterval(t);
  }, []);

  const sync = async () => {
    setBusy(true);
    setMsg(null);
    const r = await post("/api/github", JSON.stringify({ user, token }), "application/json");
    setMsg(r);
    setBusy(false);
    setToken("");
    if (r.ok) refresh();
  };
  const saveToken = async () => {
    setBusy(true);
    setMsg(null);
    const r = await post("/api/github-token", JSON.stringify({ token }), "application/json");
    setMsg(r);
    setBusy(false);
    setToken("");
  };
  const forgetToken = async () => {
    setBusy(true);
    setMsg(null);
    const r = await post("/api/github-token/forget", "{}", "application/json");
    setMsg(r);
    setBusy(false);
  };
  const del = async () => {
    setDelMsg(null);
    const r = await post("/api/delete", JSON.stringify({ scope, confirm, imports: importsToo }), "application/json");
    setDelMsg(r);
    setConfirm("");
    if (r.ok) refresh();
  };

  return (
    <Paper view="data" go={go}>
      <div className="p-mast">
        <div>
          <span className="p-lb">Page 04 / The press</span>
          <h1 className="p-disp">{t("title.data")}</h1>
          <p className="p-ital">{t("data.heroItal")}</p>
        </div>
        <div>
          <p style={{ margin: 0, fontSize: 12, lineHeight: 1.6, color: "var(--faint)" }}>
            {t("data.heroNote")}
          </p>
        </div>
      </div>

      <section className="p-sec p-wide">
        <div className="p-sechead">
          <span className="p-lb">{t("data.importsHead")}</span>
          <span className="p-lb p-lb-2">{t("data.importsSub")}</span>
        </div>
        <div className="p-grid3">
          <FileCard title={t("data.cardSpotify")} kind="spotify" accept=".zip,.json" onDone={refresh}
            hint={t("data.hintSpotify")} />
          <FileCard title={t("data.cardYoutube")} kind="youtube" accept=".zip,.json,.html" onDone={refresh}
            hint={t("data.hintYoutube")} />
          <FileCard title={t("data.cardDb")} kind="db" accept=".db,.sqlite" onDone={refresh}
            hint={t("data.hintDb")} />
        </div>
        <ActivityWatch onDone={refresh} />
      </section>

      <section className="p-sec p-wide">
        <div className="p-sechead">
          <span className="p-lb">{t("data.githubHead")}</span>
          <span className="p-lb p-lb-2">
            {gh?.token_state === "unreadable"
              ? t("data.tokenUnreadable")
              : gh?.token_stored
                ? t("data.tokenSaved")
                : t("data.publicOnly")}
          </span>
        </div>
        <div className="p-grid2">
          <div>
            <p className="p-lede" style={{ marginTop: 0 }}>
              {t("data.ghLede")}
            </p>
            <div style={{ marginTop: 14 }}>
              <input className="p-in" placeholder={t("data.ghUser")} value={user} onChange={(e) => setUser(e.target.value)} />
              <input className="p-in" style={{ marginTop: 10 }} type="password" placeholder="Token (github_pat_...)" value={token} onChange={(e) => setToken(e.target.value)} />
            </div>
            <div className="p-formrow">
              <button className="p-btn" disabled={busy || !user.trim()} onClick={sync}>{busy ? t("data.syncing") : t("data.sync")}</button>
              <button className="p-btn p-btn-sm" disabled={busy || !token.trim()} onClick={saveToken}>{t("data.saveToken")}</button>
              {gh?.token_stored && <button className="p-btn p-btn-sm" disabled={busy} onClick={forgetToken}>{t("data.forgetToken")}</button>}
            </div>
            <Note m={msg} />
          </div>
          <div>
            <div className="p-kvrow">
              <div className="p-kv">
                <span className="k">{t("data.mode")}</span>
                <i className="lead" />
                <span className="v p-num" style={{ fontSize: 14 }}>{gh ? label(gh.mode) : "-"}</span>
              </div>
              <div className="note">{tf("data.refreshEvery", { n: gh?.refresh_minutes ?? 15 })}</div>
            </div>
            <div className="p-kvrow">
              <div className="p-kv">
                <span className="k">{t("data.lastSync")}</span>
                <i className="lead" />
                <span className="v p-num" style={{ fontSize: 14 }}>{gh?.last_ok_s_ago != null ? ago(gh.last_ok_s_ago) : t("data.never")}</span>
              </div>
              {gh?.error && <div className="note" style={{ color: "var(--acc)" }}>{gh.error}</div>}
            </div>
            <div className="p-kvrow">
              <div className="p-kv">
                <span className="k">{t("data.token")}</span>
                <i className="lead" />
                <span className="v" style={{ fontSize: 12 }}>{gh?.token_stored ? t("data.saved") : t("data.none")}</span>
              </div>
              <div className="note">
                {gh?.token_state === "unreadable"
                  ? t("data.tokenEnc")
                  : gh?.token_stored
                    ? t("data.tokenEnc")
                    : t("data.publicOnlyRefresh")}
              </div>
              {gh?.token_state === "unreadable" && (
                <div className="note" style={{ color: "var(--acc)" }}>{t("data.tokenUnreadableWhy")}</div>
              )}
            </div>
          </div>
        </div>
      </section>

      <Sites />

      <AppNames />

      <section className="p-sec p-wide">
        <div className="p-sechead">
          <span className="p-lb">{t("data.fileHead")}</span>
          <span className="p-lb p-lb-2">{t("data.fileSub")}</span>
        </div>
        {info ? (
          <>
            <div className="p-kvrow">
              <div className="p-kv">
                <span className="k">{t("data.location")}</span>
                <i className="lead" />
                <span className="v p-mono" style={{ fontSize: 11.5 }}>{String(info.path)}</span>
              </div>
            </div>
            <div className="p-grid3" style={{ marginTop: 12 }}>
              {Object.entries(info)
                .filter(([k, v]) => typeof v === "number" && k !== "last_sample_ts")
                .map(([k, v]) => (
                  <div className="p-kvrow" key={k} style={{ borderBottom: 0 }}>
                    <div className="p-kv">
                      <span className="k">{label(k.replace(/_/g, " "))}</span>
                      <i className="lead" />
                      <span className="v p-num" style={{ fontSize: 14 }}>{fmtN(v as number)}</span>
                    </div>
                  </div>
                ))}
            </div>
          </>
        ) : (
          <div className="p-empty">{t("data.loading")}</div>
        )}
      </section>

      <section className="p-sec p-wide">
        <div className="p-sechead">
          <span className="p-lb">{t("data.exportHead")}</span>
          <span className="p-lb p-lb-2">{t("data.deleteWarn")}</span>
        </div>
        <div className="p-grid2">
          <div>
            <p className="p-lede" style={{ marginTop: 0 }}>
              {t("data.exportLede")}
            </p>
            <div className="p-formrow">
              <a className="p-btn" href="/api/export">{t("data.exportBtn")}</a>
            </div>
          </div>
          <div className="p-plate" style={{ borderColor: "var(--acc)" }}>
            <h3>{t("data.deleteHead")}</h3>
            <p>{t("data.deleteHint")}</p>
            <select className="p-sel" value={scope} onChange={(e) => setScope(e.target.value)}>
              <option value="all">{t("data.scopeAll")}</option>
              <option value="screen">{t("data.scopeScreen")}</option>
              <option value="spotify">{t("data.scopeSpotify")}</option>
              <option value="youtube">{t("data.scopeYoutube")}</option>
              <option value="github">{t("data.scopeGithub")}</option>
            </select>
            <input className="p-in" style={{ marginTop: 10 }} placeholder={t("data.deleteType")} value={confirm} onChange={(e) => setConfirm(e.target.value)} />
            <label className="p-lb" style={{ display: "flex", gap: 8, alignItems: "center", marginTop: 12, textTransform: "none", letterSpacing: "0.02em", fontFamily: '"Space Grotesk", system-ui, sans-serif', fontSize: 11.5 }}>
              <input type="checkbox" checked={importsToo} onChange={(e) => setImportsToo(e.target.checked)} /> {t("data.alsoRaw")}
            </label>
            <div className="p-formrow">
              <button className="p-btn p-btn-acc" disabled={confirm !== "DELETE"} onClick={del}>{tf("data.deleteBtn", { what: scope === "all" ? t("data.deleteEverything") : t(SCOPE_KEY[scope]) })}</button>
            </div>
            <Note m={delMsg} />
          </div>
        </div>
      </section>

      <div className="p-foot">
        <p><span className="p-lb">{t("data.footLiveLb")}</span>{t("data.footLive")}</p>
        <p><span className="p-lb">{t("data.footSentLb")}</span>{t("data.footSent")}</p>
        <p><span className="p-lb">{t("data.footImportsLb")}</span>{t("data.footImports")}</p>
        <p><span className="p-lb">{t("data.footMissingLb")}</span>{t("data.footMissing")}</p>
      </div>

      <Wordmark />
    </Paper>
  );
}
