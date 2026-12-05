/** The two languages the page speaks. English is the default; the choice is stored with the other
 *  preferences, so it survives closing the app the same way the theme does.
 *
 *  Stage one covers the frame: the nav, the page titles and the toggle. The copy inside each page
 *  moves over section by section through this same table. */

import { useEffect, useState } from "react";
import { getSetting, setSetting } from "./settings";

export type Locale = "en" | "ar";

const EN = {
  "nav.stats": "Stats",
  "nav.dashboard": "Dashboard",
  "nav.wrapped": "Wrapped",
  "nav.data": "Data",
  "title.stats": "Stats",
  "title.dashboard": "Dashboard",
  "title.data": "Data",
  "title.spotify": "Listening",
  "title.youtube": "Watching",
  "title.github": "Committing",
  "title.screen": "Screen time",
  "mode.light": "Light mode",
  "mode.dark": "Dark mode",
  "lang.other": "العربية",
  "lang.aria": "Switch to Arabic",
  // The Wrapped sheet: the period words, the cover, the four sections and the prose that carries
  // the numbers. The Latin numerals, the page markers and the column headers stay as they are.
  "tab.week": "This week",
  "tab.lastweek": "Last week",
  "tab.month": "Month",
  "tab.year": "This year",
  "period.week": "This week",
  "period.lastweek": "Last week",
  "period.month": "This month",
  "period.year": "This year",
  "wrap.cover": "{word}, wrapped.",
  "wrap.measured": "Every figure was measured on this PC or imported from your own export.",
  "wrap.noEstimate": "Nothing is estimated, and nothing is scaled up.",
  "wrap.screen": "Screen time",
  "wrap.listening": "Listening",
  "wrap.watching": "Watching",
  "wrap.committing": "Committing",
  "wrap.ledger": "The ledger",
  "wrap.apps": "Apps",
  "wrap.noData": "no data",
  "wrap.noApps": "no apps",
  "wrap.noPlays": "no plays",
  "wrap.noHistory": "no history",
  "wrap.notSynced": "not synced",
  "wrap.synced": "synced",
  "wrap.counted": "counted",
  "wrap.measuredState": "measured",
  "wrap.noSamples": "no samples",
  "wrap.trackerRunning": "with the tracker running",
  "wrap.ofListening": "of listening",
  "wrap.videosWatched": "videos watched",
  "wrap.commitsPushed": "commits pushed",
  "wrap.mostFrom": "most from {name}",
  "wrap.mostIn": "most in {name}",
  "wrap.topArtist": "Your most played, {n} minutes together",
  "wrap.tracks": "Most played tracks",
  "wrap.recent": "Recently watched",
  "wrap.languages": "Languages",
  "wrap.plays": "plays",
  "wrap.spent": "You spent {dur} in front of this screen during {period}{top}",
  "wrap.spentTop": ", and {name} took the largest share of it at {dur}",
  "wrap.nothingRecorded": "The tracker recorded nothing in {period}.",
  "wrap.nothingPlayed": "Nothing played in this period. Import your Spotify export on the Data page, or let the tracker catch songs as they play.",
  "wrap.watchNote": "Counted from your YouTube watch history and from videos the tracker caught live. Videos are counted; minutes are not shown, because neither source reports watch time.",
  "wrap.noWatch": "No watch history for this period. Import your Takeout on the Data page and this section fills in.",
  "wrap.githubNote": "From the GitHub API: commits in the repositories you pushed to most recently. The language list covers every synced repo, not only this period.",
  "wrap.githubNotSynced": "GitHub is not synced yet. Add your username on the Data page; a token is optional and only raises the API limit.",
  "wrap.sourcesOf": "{n} of 4 sources",
  "wrap.min": "min",
  "wrap.websites": "Websites are counted alongside apps by the browser extension",
  "wrap.missing": "Missing from this report, {n} of 4 sources.",
  "wrap.missingTail": "No number is printed where nothing was recorded.",
  "wrap.missingScreen": "screen time: no tracker samples in this period",
  "wrap.missingListening": "listening: no plays in this period",
  "wrap.missingWatching": "watching: no watch history in this period",
  "wrap.missingGithubOff": "committing: GitHub is not synced yet",
  "wrap.missingGithubNone": "committing: no commits in this period",
  "wrap.footScreen": "Tracker samples of the window in front. Idle gaps are not counted.",
  "wrap.footListening": "Spotify export and tracked plays. Under 30 seconds is a skip.",
  "wrap.footWatching": "YouTube history and live captures. Videos, not minutes.",
  "wrap.footCommitting": "GitHub API. Languages cover all synced repos.",
  "wrap.rowsLine": "{s} samples \u00b7 {c} commits \u00b7 {p} plays \u00b7 {v} videos",
  "wrap.notAvailable": "Not available from these sources",
  "wrap.notAvailableTail": "YouTube watch time, app time before tracking, other devices.",
  "wrap.reading": "Reading the record\u2026",
};

const AR: Record<keyof typeof EN, string> = {
  "nav.stats": "الإحصاءات",
  "nav.dashboard": "الرئيسية",
  "nav.wrapped": "الملخّص",
  "nav.data": "البيانات",
  "title.stats": "الإحصاءات",
  "title.dashboard": "الرئيسية",
  "title.data": "البيانات",
  "title.spotify": "السماع",
  "title.youtube": "المشاهدة",
  "title.github": "الكوميتات",
  "title.screen": "وقت الشاشة",
  "mode.light": "الوضع الفاتح",
  "mode.dark": "الوضع الغامق",
  "lang.other": "English",
  "lang.aria": "التبديل إلى الإنجليزية",
  "tab.week": "الأسبوع ده",
  "tab.lastweek": "الأسبوع اللي فات",
  "tab.month": "الشهر",
  "tab.year": "السنة دي",
  "period.week": "الأسبوع ده",
  "period.lastweek": "الأسبوع اللي فات",
  "period.month": "الشهر ده",
  "period.year": "السنة دي",
  "wrap.cover": "{word}، wrapped.",
  "wrap.measured": "كل رقم هنا اتقاس على الجهاز ده، أو اتجاب من الإكسبورت بتاعك.",
  "wrap.noEstimate": "مفيش حاجة مقدّرة، ومفيش حاجة مكبّرة.",
  "wrap.screen": "الوقت على الشاشة",
  "wrap.listening": "السماع",
  "wrap.watching": "المشاهدة",
  "wrap.committing": "الكوميتات",
  "wrap.ledger": "السجل",
  "wrap.apps": "التطبيقات",
  "wrap.noData": "مفيش بيانات",
  "wrap.noApps": "مفيش تطبيقات",
  "wrap.noPlays": "مفيش تشغيل",
  "wrap.noHistory": "مفيش سجل",
  "wrap.notSynced": "مش متزامن",
  "wrap.synced": "متزامن",
  "wrap.counted": "متحسب",
  "wrap.measuredState": "مقاس",
  "wrap.noSamples": "مفيش عينات",
  "wrap.trackerRunning": "والتراكر شغال",
  "wrap.ofListening": "من السماع",
  "wrap.videosWatched": "فيديوهات اتفرجت عليها",
  "wrap.commitsPushed": "كوميتات اتبعتت",
  "wrap.mostFrom": "أكترهم من {name}",
  "wrap.mostIn": "أكترهم في {name}",
  "wrap.topArtist": "أكتر حاجة سمعتها، {n} دقيقة مع بعض",
  "wrap.tracks": "أكتر أغاني اتسمعت",
  "wrap.recent": "اتفرجت عليه قريب",
  "wrap.languages": "اللغات",
  "wrap.plays": "تشغيل",
  "wrap.spent": "قعدت {dur} قدام الشاشة {period}{top}",
  "wrap.spentTop": "، و{name} واخد أكبر نصيب بـ{dur}",
  "wrap.nothingRecorded": "التراكر مسجلش حاجة {period}.",
  "wrap.nothingPlayed": "مفيش حاجة اتشغلت في الفترة دي. استورد إكسبورت سبوتيفاي من صفحة البيانات، أو سيب التراكر يسجل الأغاني وهي شغالة.",
  "wrap.watchNote": "محسوبة من تاريخ يوتيوب ومن الفيديوهات اللي التراكر لحقها. الفيديوهات بتتحسب، والدقايق مش معروضة لأن مفيش مصدر بيقول مدة المشاهدة.",
  "wrap.noWatch": "مفيش سجل مشاهدة في الفترة دي. استورد Takeout من صفحة البيانات، والقسم ده يتملى.",
  "wrap.githubNote": "من GitHub API: الكوميتات في الريبوهات اللي عملتلها push آخر مرة. قائمة اللغات لكل الريبوهات المتزامنة، مش الفترة دي بس.",
  "wrap.githubNotSynced": "GitHub لسه مش متزامن. ضيف اسم المستخدم بتاعك في صفحة البيانات؛ التوكن اختياري وبس بيرفع حد الـAPI.",
  "wrap.sourcesOf": "{n} من 4 مصادر",
  "wrap.min": "دقيقة",
  "wrap.websites": "المواقع بتتحسب مع التطبيقات عن طريق إضافة المتصفح",
  "wrap.missing": "ناقص من التقرير ده {n} من 4 مصادر.",
  "wrap.missingTail": "مفيش رقم بيتطبع مكان ما مفيش حاجة متسجلة.",
  "wrap.missingScreen": "الوقت على الشاشة: مفيش عينات من التراكر في الفترة دي",
  "wrap.missingListening": "السماع: مفيش تشغيل في الفترة دي",
  "wrap.missingWatching": "المشاهدة: مفيش سجل مشاهدة في الفترة دي",
  "wrap.missingGithubOff": "الكوميتات: GitHub لسه مش متزامن",
  "wrap.missingGithubNone": "الكوميتات: مفيش كوميتات في الفترة دي",
  "wrap.footScreen": "عينات من النافذة اللي قدامك. وقت الخمول مش محسوب.",
  "wrap.footListening": "إكسبورت سبوتيفاي والتشغيل اللي التراكر سجله. أقل من 30 ثانية بيتحسب سكيب.",
  "wrap.footWatching": "تاريخ يوتيوب واللي اتسجل لايف. فيديوهات، مش دقايق.",
  "wrap.footCommitting": "من GitHub API. اللغات لكل الريبوهات المتزامنة.",
  "wrap.rowsLine": "{s} عينة \u00b7 {c} كوميت \u00b7 {p} تشغيل \u00b7 {v} فيديو",
  "wrap.notAvailable": "مش موجود في المصادر دي",
  "wrap.notAvailableTail": "مدة المشاهدة على يوتيوب، ووقت التطبيقات قبل التتبع، والأجهزة التانية.",
  "wrap.reading": "بيقرا السجل…",
};

export type Key = keyof typeof EN;

let current: Locale = "en";
const listeners = new Set<() => void>();

export const locale = (): Locale => current;

/** The direction and the language go on <html>, so the browser shapes the Arabic text and every
 *  row, grid and flex line mirrors without a class on each one. */
/** The Arabic faces are served as separate files and only fetched when Arabic is on, so the page
 *  stays under 520 KB and a reader who never switches pays nothing for them. */
function ensureArabicFonts() {
  if (document.getElementById("uw-arabic-fonts")) return;
  const link = document.createElement("link");
  link.id = "uw-arabic-fonts";
  link.rel = "stylesheet";
  link.href = "/api/fonts/arabic.css";
  document.head.appendChild(link);
}

export function applyLocale(l: Locale) {
  current = l;
  document.documentElement.lang = l;
  document.documentElement.dir = l === "ar" ? "rtl" : "ltr";
  if (l === "ar") ensureArabicFonts();
}

export function initLocale() {
  // A hash override for screenshots and tests, the same way the theme takes one.
  const forced = /(?:^|[#&?])lang=(en|ar)\b/.exec(location.hash)?.[1];
  if (forced === "en" || forced === "ar") {
    applyLocale(forced);
    return;
  }
  const saved = getSetting("ui.locale", "en");
  applyLocale(saved === "ar" ? "ar" : "en");
}

export function setLocale(l: Locale) {
  applyLocale(l);
  setSetting("ui.locale", l);
  listeners.forEach((f) => f());
}

export const t = (key: Key): string => (current === "ar" ? AR[key] : EN[key]);

/** A count with its noun in the shape the language wants: "3 videos", "12 فيديو", "فيديو واحد".
 *  Arabic counts by the last two digits, and a person says five videos but twelve video. */
export function counted(n: number, en: [string, string], ar: [string, string, string, string]): string {
  if (current === "ar") {
    const [one, two, few, many] = ar;
    if (n === 1) return one;
    if (n === 2) return two;
    if (n >= 3 && n <= 10) return `${n} ${few}`;
    return `${n} ${many}`;
  }
  return `${n} ${n === 1 ? en[0] : en[1]}`;
}

/** A sentence with its numbers and names dropped in, so the words around them are the language's
 *  own and not a translation of an English word order. */
export function tf(key: Key, vars: Record<string, string | number>): string {
  let out = t(key);
  for (const [k, v] of Object.entries(vars)) out = out.split(`{${k}}`).join(String(v));
  return out;
}

const AR_MONTHS = ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"];

/** The month a YYYY-MM names, in the language on screen. */
export function monthWord(month: string): string {
  const [y, m] = month.split("-").map(Number);
  if (current === "ar") return `${AR_MONTHS[m - 1] ?? ""} ${y}`;
  return new Date(y, m - 1, 1).toLocaleDateString("en-GB", { month: "long", year: "numeric" });
}


/** Re-renders the calling component when the language changes. */
export function useLocale(): Locale {
  const [l, setL] = useState<Locale>(current);
  useEffect(() => {
    const f = () => setL(current);
    listeners.add(f);
    return () => { listeners.delete(f); };
  }, []);
  return l;
}
