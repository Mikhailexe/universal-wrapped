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
