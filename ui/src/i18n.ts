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
  "title.other": "Other media",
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
  "wrap.rowsLine": "{s} \u00b7 {c} \u00b7 {p} \u00b7 {v}",
  "wrap.notAvailable": "Not available from these sources",
  "wrap.notAvailableTail": "YouTube watch time, app time before tracking, other devices.",
  "wrap.reading": "Reading the record\u2026",
  // The Dashboard: the same sheet, one page up. The rails and the table headers stay Latin.
  "dash.subtitle": "{period} \u00b7 five sources, measured on this PC",
  "dash.noEstimate": "Nothing here is estimated. Time the tracker was off is missing, not zero, and every row says which source it came from.",
  "dash.noAppsSeen": "no apps seen",
  "dash.atTheScreen": "at the screen",
  "dash.topAppShare": "{name} took {p}% of it",
  "dash.noSamplesPeriod": "no samples in this period",
  "dash.emptyDb": "This database has no screen-time samples.",
  "dash.emptyPeriod": "No samples in this period.",
  "dash.emptyDbHow": "Run wrapped track in the project folder, on the same wrapped.db as below.",
  "dash.lastSampleQ": "Last sample: {when}. Is the tracker still running?",
  "dash.sampledNote": "Sampled from the active window; gaps over 30 seconds are not counted",
  "dash.ofMusic": "of music",
  "dash.mostOfIt": "most of it {name}",
  "dash.nothingPeriod": "nothing in this period",
  "dash.withMusicOn": "With music on",
  "dash.crossNote": "{music} of the {tracked} at the screen. Only two sources together can say this.",
  "dash.crossNeed": "needs screen samples and plays in the same period",
  "dash.noPlaysImport": "No plays in this period. Import your export on the Data page.",
  "dash.websites": "Websites",
  "dash.tracked": "{n} tracked",
  "dash.extReporting": "The extension is reporting, but no site is tracked yet. Track one on the Data page and it is counted like an app.",
  "dash.extNothing": "Nothing reported yet. Load the extension from the extension folder and the site in front of you is counted like an app.",
  "dash.today": "today",
  "dash.commits": "commits",
  "dash.languagesAcross": "Across every synced repo, not just this period.",
  "dash.notSyncedTitle": "Not synced yet.",
  "dash.notSyncedPre": "In PowerShell, in the project folder:",
  "dash.notSyncedPost": "A token is optional and raises the API limit from 60 to 5000 an hour.",
  "dash.videos": "videos",
  "dash.noWatchPeriod": "No watch history in this period. Import your Takeout on the Data page.",
  "dash.rightNow": "Right now.",
  "dash.theMachine": "The machine",
  "dash.behindNumbers": "what is behind the numbers",
  "dash.database": "Database",
  "dash.screenSamples": "Screen samples",
  "dash.lastAgo": "last {ago}",
  "dash.commitsLabel": "Commits",
  "dash.synced": "synced",
  "dash.spotifyPlays": "Spotify plays",
  "dash.importedTracked": "imported and tracked",
  "dash.youtubeLabel": "YouTube",
  "dash.historyLive": "history and live",
  "dash.sites": "Sites",
  "dash.extReports": "extension reports",
  "dash.nothingReported": "nothing reported",
  "dash.stateOfRecord": "The state of the record",
  "dash.stateLede": "Five sources, five different gaps. Where a source has nothing, the sheet says so rather than printing a zero.",
  "dash.footWebsites": "The site in front, from the browser extension. Page contents are never read.",
  "dash.noSamplesYet": "no tracker samples yet",
  "dash.lastSample": "last sample {ago}",
  "dash.githubNotSynced": "GitHub not synced",
  "dash.nothingYet": "Nothing yet.",
  // The Stats sheet: eight periods, five sources, the ranked tables, the gauges and the footer.
  // The backend speaks English, so its own words (period names, tab names, caveats) are mapped in
  // AR_LABELS below rather than translated at the source.
  "stat.measure": "01 / The measure",
  "stat.ranked": "02 / {tab}",
  "stat.rhythm": "03 / The rhythm",
  "stat.gauges": "04 / The gauges",
  "stat.coverage": "05 / Tracker coverage",
  "stat.recent": "06 / {recent}",
  "label.period": "Period",
  "stat.year": "07 / The year",
  "stat.rankBy": "Rank by",
  "stat.size": "size",
  "stat.time": "time",
  "stat.nothing": "nothing",
  "stat.noRows": "No {what} in this period.",
  "stat.noRowsScreen": "tracker samples",
  "stat.noRowsGithub": "commits",
  "stat.noRowsYoutube": "watch history",
  "stat.noRowsSpotify": "plays",
  "stat.noRowsOther": "plays",
  "stat.dbInUse": "Database in use:",
  "stat.rowsTotal": "{n} in total.",
  "stat.wrongFile": "This file has no data for this source. If you expected data, you are probably looking at a different wrapped.db than the one you imported into. Set the right one once in PowerShell: setx WRAPPED_DB \"C:\\\\full\\\\path\\\\wrapped.db\" then reopen the app.",
  "stat.importExport": "Import your export:",
  "stat.importTakeout": "Import your Takeout:",
  "stat.sync": "Sync:",
  "stat.runTrack": "Run wrapped track and let it collect.",
  "stat.peak": "peak {h}",
  "stat.peakNone": "no peak",
  "stat.coverageLabel": "coverage",
  "stat.seen": "seen",
  "stat.daysActive": "days active",
  "stat.peakHour": "peak hour",
  "stat.topShare": "top share",
  "stat.top": "top",
  "stat.daysCount": "{a}/{b} days",
  "stat.dayTip": "{date}: {min} min recorded",
  "stat.covLine": "Recorded something in {m} on {d} of {t} days in this period: {p}% of the time that has passed. Tracking started on {since}. Time the tracker was off is missing, not zero.",
  "stat.covTrunc": " Showing the newest 90 days of this period.",
  "stat.nothingYet": "Nothing yet.",
  "stat.yearNote": "52 weeks, one square a day, Monday first. Inside each square the dots print denser the more that day holds; an empty day keeps a single faint screen. {a} of {b} days carry data.",
  "stat.footSource": "Source",
  "stat.footState": "State",
  "stat.footRows": "Rows in database",
  "stat.footPeak": "Peak hour",
  "stat.footBusiest": "Busiest day",
  "stat.footTop": "Top item",
  "stat.footElsewhere": "Elsewhere",
  "stat.footCaveats": "Caveats",
  "stat.footUnavailable": "Not available from this source",
  "stat.stateOk": "data in range",
  "stat.stateNone": "nothing imported",
  "stat.stateOut": "outside range",
  "stat.unknownFile": "unknown file",
  "stat.noData": "no data",
  "stat.none": "none",
  "stat.topN": "Top {n}, ranked by {by}",
  "stat.loadFailed": "Could not load: {e}",
  "stat.nothingRecorded": "nothing recorded in this period",
  "stat.ofListening": "{dur} of listening",
  "stat.atScreen": "{dur} at the screen",
  "stat.ofPlayback": "{dur} of playback",
  "stat.recent.spotify": "Recently played",
  "stat.recent.youtube": "Recently watched",
  "stat.recent.github": "Latest commits",
  "stat.recent.screen": "Recent apps",
  "stat.recent.other": "Recently played",
  "stat.nothingImportedTitle": "Nothing imported yet.",
  "stat.noDataTitle": "No data in this period.",
  "stat.nothingImportedBody": "Nothing has been imported for {src} yet, so every number here is unknown. Unknown is not zero, so none of them is shown as one.",
  "stat.outsideBody": "Your {src} data covers {first} to {last}. This period falls outside that range, which is not the same as no activity.",
  "data.chooseFile": "Choose file",
  "data.importingLong": "Importing, big files take a minute",
  "data.awLede": "Its own history of the window in front, including the time before this app was installed. Where both recorded a minute, the tracker here wins.",
  "data.awLocal": "Local app",
  "data.awAnswering": "answering",
  "data.awAnsweringV": "answering, version {v}",
  "data.awNotFound": "not found",
  "data.awNothingOnPort": "Nothing answered on port 5600. ",
  "data.awExplain": "ActivityWatch is a separate free app from activitywatch.net; it has to be installed and running on this PC.",
  "data.imported": "Imported",
  "data.windowChanges": "window changes, {from} to {to}",
  "data.importing": "Importing",
  "data.importLast30": "Import the last 30 days",
  "data.appNamesHead": "04 / App names",
  "data.appsIn30": "{n} apps in 30 days",
  "data.appNamesLede": "The process behind the window in front. Type over a name and it is used everywhere.",
  "data.noAppsYet": "No apps recorded yet.",
  "data.noAppsBody": "The tracker writes a sample every few seconds while this PC is in use.",
  "data.yourName": " · your name, process calls it {auto}",
  "data.reset": "Reset",
  "data.resetTitle": "Go back to the name worked out from the process",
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
  "title.other": "ميديا تانية",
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
  "wrap.rowsLine": "{s} \u00b7 {c} \u00b7 {p} \u00b7 {v}",
  "wrap.notAvailable": "مش موجود في المصادر دي",
  "wrap.notAvailableTail": "مدة المشاهدة على يوتيوب، ووقت التطبيقات قبل التتبع، والأجهزة التانية.",
  "wrap.reading": "بيقرا السجل…",
  "dash.subtitle": "{period} · خمس مصادر، كلها متقاسة على الجهاز ده",
  "dash.noEstimate": "مفيش حاجة هنا مقدّرة. الوقت اللي التراكر كان قافل فيه ناقص، مش صفر، وكل سطر بيقول جاي من أنهي مصدر.",
  "dash.noAppsSeen": "مفيش تطبيقات",
  "dash.atTheScreen": "على الشاشة",
  "dash.topAppShare": "{name} واخد {p}% منه",
  "dash.noSamplesPeriod": "مفيش عينات في الفترة دي",
  "dash.emptyDb": "قاعدة البيانات دي مفيش فيها عينات وقت شاشة.",
  "dash.emptyPeriod": "مفيش عينات في الفترة دي.",
  "dash.emptyDbHow": "شغّل wrapped track في فولدر المشروع، على نفس الـwrapped.db اللي تحت.",
  "dash.lastSampleQ": "آخر عينة: {when}. التراكر لسه شغال؟",
  "dash.sampledNote": "العينات من النافذة النشطة؛ أي فجوة أطول من 30 ثانية مش بتتحسب",
  "dash.ofMusic": "موسيقى",
  "dash.mostOfIt": "أكترها {name}",
  "dash.nothingPeriod": "مفيش حاجة في الفترة دي",
  "dash.withMusicOn": "والموسيقى شغالة",
  "dash.crossNote": "{music} من {tracked} على الشاشة. مفيش غير مصدرين مع بعض يقدروا يقولوا كده.",
  "dash.crossNeed": "محتاج عينات شاشة وتشغيل في نفس الفترة",
  "dash.noPlaysImport": "مفيش تشغيل في الفترة دي. استورد الإكسبورت بتاعك من صفحة البيانات.",
  "dash.websites": "المواقع",
  "dash.tracked": "{n} متتبع",
  "dash.extReporting": "الإضافة بتبعت، بس مفيش موقع متتبع لسه. تتبع واحد من صفحة البيانات ويتحسب زي أي تطبيق.",
  "dash.extNothing": "مفيش حاجة وصلت لسه. حمّل الإضافة من فولدر extension، والموقع اللي قدامك هيتحسب زي أي تطبيق.",
  "dash.today": "النهاردة",
  "dash.commits": "كوميت",
  "dash.languagesAcross": "على كل الريبوهات المتزامنة، مش الفترة دي بس.",
  "dash.notSyncedTitle": "لسه مش متزامن.",
  "dash.notSyncedPre": "في PowerShell، جوه فولدر المشروع:",
  "dash.notSyncedPost": "التوكن اختياري وبيرفع حد الـAPI من 60 لـ5000 في الساعة.",
  "dash.videos": "فيديو",
  "dash.noWatchPeriod": "مفيش سجل مشاهدة في الفترة دي. استورد Takeout من صفحة البيانات.",
  "dash.rightNow": "دلوقتي.",
  "dash.theMachine": "الجهاز",
  "dash.behindNumbers": "اللي ورا الأرقام",
  "dash.database": "قاعدة البيانات",
  "dash.screenSamples": "عينات الشاشة",
  "dash.lastAgo": "آخر عينة {ago}",
  "dash.commitsLabel": "الكوميتات",
  "dash.synced": "متزامن",
  "dash.spotifyPlays": "تشغيل سبوتيفاي",
  "dash.importedTracked": "مستورد ومتسجل",
  "dash.youtubeLabel": "يوتيوب",
  "dash.historyLive": "تاريخ و لايف",
  "dash.sites": "المواقع",
  "dash.extReports": "تقارير الإضافة",
  "dash.nothingReported": "مفيش حاجة وصلت",
  "dash.stateOfRecord": "حالة السجل",
  "dash.stateLede": "خمس مصادر، وخمس فجوات مختلفة. لو مصدر مفيهوش حاجة، الورقة بتقول كده بدل ما تطبع صفر.",
  "dash.footWebsites": "الموقع اللي قدامك، من إضافة المتصفح. محتوى الصفحات مش بيتقرا أبدًا.",
  "dash.noSamplesYet": "مفيش عينات من التراكر لسه",
  "dash.lastSample": "آخر عينة {ago}",
  "dash.githubNotSynced": "GitHub مش متزامن",
  "dash.nothingYet": "لسه مفيش حاجة.",
  // الإحصاءات: تمان فترات، أربع مصادر، الجداول المرتبة، المؤشرات، والفوتر.
  "stat.measure": "01 / القياس",
  "stat.ranked": "02 / {tab}",
  "stat.rhythm": "03 / الإيقاع",
  "stat.gauges": "04 / المؤشرات",
  "stat.coverage": "05 / تغطية التراكر",
  "stat.recent": "06 / {recent}",
  "label.period": "الفترة",
  "stat.year": "07 / السنة",
  "stat.rankBy": "الترتيب حسب",
  "stat.size": "الحجم",
  "stat.time": "الوقت",
  "stat.nothing": "مفيش",
  "stat.noRows": "مفيش {what} في الفترة دي.",
  "stat.noRowsScreen": "عينات تتبع",
  "stat.noRowsGithub": "كوميتات",
  "stat.noRowsYoutube": "سجل مشاهدة",
  "stat.noRowsSpotify": "تشغيل",
  "stat.noRowsOther": "تشغيلات",
  "stat.dbInUse": "قاعدة البيانات اللي شغالة:",
  "stat.rowsTotal": "{n} سطر في الإجمالي.",
  "stat.wrongFile": "الملف ده مفيهوش بيانات للمصدر ده. لو كنت متوقع بيانات، يبقى غالبًا بتبص على wrapped.db تاني غير اللي استوردت فيه. حدّد الصح مرة واحدة في PowerShell: setx WRAPPED_DB \"C:\\\\full\\\\path\\\\wrapped.db\" وبعدين افتح التطبيق تاني.",
  "stat.importExport": "استورد الإكسبورت بتاعك:",
  "stat.importTakeout": "استورد الـTakeout بتاعك:",
  "stat.sync": "زامن:",
  "stat.runTrack": "شغّل wrapped track وسيبه يجمع.",
  "stat.peak": "أعلى {h}",
  "stat.peakNone": "مفيش قمة",
  "stat.coverageLabel": "التغطية",
  "stat.seen": "اتشاف",
  "stat.daysActive": "أيام فيها بيانات",
  "stat.peakHour": "أكتر ساعة",
  "stat.topShare": "نصيب الأول",
  "stat.top": "الأول",
  "stat.daysCount": "{a}/{b} يوم",
  "stat.dayTip": "{date}: {min} دقيقة متسجلة",
  "stat.covLine": "اتسجل حاجة في {m} على {d} من {t} يوم في الفترة دي: {p}% من الوقت اللي فات. التتبع بدأ {since}. الوقت اللي التراكر كان مقفول فيه ناقص، مش صفر.",
  "stat.covTrunc": " بنعرض آخر 90 يوم من الفترة دي.",
  "stat.nothingYet": "لسه مفيش حاجة.",
  "stat.yearNote": "52 أسبوع، مربع لكل يوم، والاتنين الأول. جوه كل مربع النقط بتزيد كل ما اليوم يبقى فيه أكتر؛ واليوم الفاضي بيفضل فيه شاشة خفيفة واحدة. {a} من {b} يوم فيهم بيانات.",
  "stat.footSource": "المصدر",
  "stat.footState": "الحالة",
  "stat.footRows": "الأسطر في قاعدة البيانات",
  "stat.footPeak": "أكتر ساعة",
  "stat.footBusiest": "أكتر يوم",
  "stat.footTop": "أول حاجة",
  "stat.footElsewhere": "في مكان تاني",
  "stat.footCaveats": "ملاحظات",
  "stat.footUnavailable": "مش متاح من المصدر ده",
  "stat.stateOk": "فيها بيانات في الفترة",
  "stat.stateNone": "مفيش حاجة اتحمّلت",
  "stat.stateOut": "بره الفترة",
  "stat.unknownFile": "ملف مش معروف",
  "stat.noData": "مفيش بيانات",
  "stat.none": "مفيش",
  "stat.topN": "أول {n}، مرتبين حسب {by}",
  "stat.loadFailed": "مش عارف يحمّل: {e}",
  "stat.nothingRecorded": "مفيش حاجة متسجلة في الفترة دي",
  "stat.ofListening": "{dur} سماع",
  "stat.atScreen": "{dur} على الشاشة",
  "stat.ofPlayback": "{dur} من التشغيل",
  "stat.recent.spotify": "اتسمع قريب",
  "stat.recent.youtube": "اتفرجت عليه قريب",
  "stat.recent.github": "آخر الكوميتات",
  "stat.recent.screen": "آخر التطبيقات",
  "stat.recent.other": "آخر اللي اتشغّل",
  "stat.nothingImportedTitle": "لسه مفيش حاجة اتحمّلت.",
  "stat.noDataTitle": "مفيش بيانات في الفترة دي.",
  "stat.nothingImportedBody": "لسه مفيش حاجة اتحمّلت لـ{src}، فكل رقم هنا مش معروف. والمش معروف مش صفر، فمفيش رقم منهم بيتطبع كصفر.",
  "stat.outsideBody": "بيانات {src} عندك من {first} لـ{last}. الفترة دي بره المدى ده، وده مش معناه إن مفيش نشاط.",
  "data.chooseFile": "اختار ملف",
  "data.importingLong": "بيتحمّل، الملفات الكبيرة بتاخد دقيقة",
  "data.awLede": "تاريخ لوحده للنافذة اللي قدامك، وكمان الوقت اللي قبل ما التطبيق ده يتثبّت. لو الاتنين سجّلوا نفس الدقيقة، التراكر بتاعنا هو اللي بيتحسب.",
  "data.awLocal": "التطبيق المحلي",
  "data.awAnswering": "شغّال",
  "data.awAnsweringV": "شغّال، نسخة {v}",
  "data.awNotFound": "مش موجود",
  "data.awNothingOnPort": "مفيش حاجة ردّت على البورت 5600. ",
  "data.awExplain": "ActivityWatch تطبيق تاني مجاني من activitywatch.net، ولازم يكون متثبّت وشغّال على الجهاز ده.",
  "data.imported": "اتحمّل",
  "data.windowChanges": "تغيير نافذة، من {from} لـ{to}",
  "data.importing": "بيتحمّل",
  "data.importLast30": "حمّل آخر 30 يوم",
  "data.appNamesHead": "04 / أسماء التطبيقات",
  "data.appsIn30": "{n} تطبيق في 30 يوم",
  "data.appNamesLede": "العملية اللي ورا النافذة اللي قدامك. اكتب فوق الاسم وهو بيتستخدم في كل حاجة.",
  "data.noAppsYet": "لسه مفيش تطبيقات متسجلة.",
  "data.noAppsBody": "التراكر بيكتب عينة كل كام ثانية طول ما الجهاز شغّال.",
  "data.yourName": " · اسمك، والعملية اسمها {auto}",
  "data.reset": "رجّع",
  "data.resetTitle": "رجّع الاسم اللي العملية بتقوله",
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

/* The backend is English: period names, tab names, column headers, KPI labels and the caveats all
   arrive as English strings. Rather than teach the Rust to speak Arabic, the page maps the words it
   knows and prints anything else as it came. */
const AR_LABELS: Record<string, string> = {
  Today: "النهارده",
  "This week": "الأسبوع ده",
  "This month": "الشهر ده",
  "Last month": "الشهر اللي فات",
  "Last 4 weeks": "آخر 4 أسابيع",
  "Last 6 months": "آخر 6 شهور",
  "This year": "السنة دي",
  "All time": "من الأول",
  "screen time": "وقت الشاشة",
  "Screen time": "وقت الشاشة",
  Tracks: "الأغاني", Track: "الأغنية",
  Artists: "الفنانين", Artist: "الفنان",
  Albums: "الألبومات", Album: "الألبوم",
  Videos: "الفيديوهات", Video: "الفيديو",
  Channels: "القنوات", Channel: "القناة",
  Repos: "الريبوهات", Repository: "الريبو", Repositories: "ريبوهات",
  Languages: "اللغات", Language: "اللغة",
  Apps: "التطبيقات", App: "التطبيق",
  Windows: "النوافذ", "Window title": "عنوان النافذة",
  Plays: "تشغيل", Watches: "مشاهدة", Commits: "كوميتات",
  "Active days": "أيام فيها نشاط",
  "Daily average": "المتوسط اليومي",
  "Listening time": "وقت السماع",
  "Longest streak": "أطول سلسلة",
  "Peak hour": "أكتر ساعة",
  "Unique videos": "فيديوهات مختلفة",
  "Videos watched": "فيديوهات اتفرجت عليها",
  "tracks played": "أغاني اتشغلت",
  "different artists": "فنانين مختلفين",
  "different songs": "أغاني مختلفة",
  "most listening": "أكتر سماع",
  "different channels": "قنوات مختلفة",
  "not counting rewatches": "من غير إعادة المشاهدة",
  "days with a watch": "أيام فيها مشاهدة",
  "most watching": "أكتر مشاهدة",
  "with commits": "فيها كوميتات",
  "days with a commit": "أيام فيها كوميت",
  "days in a row": "أيام ورا بعض",
  "most commits": "أكتر كوميتات",
  "different apps": "تطبيقات مختلفة",
  "days with tracking": "أيام فيها تتبع",
  "per active day": "لكل يوم فيه نشاط",
  "most active": "أكتر نشاط",
  "Source: your Spotify export, plus songs recorded by `wrapped track` on this PC. Plays under 30 seconds count as skips and are left out.":
    "المصدر: الإكسبورت بتاع Spotify، وأغاني سجّلها wrapped track على الجهاز ده. التشغيل اللي أقل من 30 ثانية بيتحسب سكيب وبيتسيب برّه.",
  "Source: your Google Takeout watch history, plus videos the tracker recorded live from the browser's media session while a YouTube tab was in front. Counts only, no watch time. HTML exports read the clock as this PC's local time.":
    "المصدر: سجل المشاهدة من Google Takeout، وفيديوهات التراكر سجّلها لايف من الـmedia session بتاعة المتصفح لما كان فيه تاب يوتيوب قدامك. أعداد بس، من غير وقت مشاهدة. إكسبورت الـHTML بيقرا الساعة كوقت الجهاز المحلي.",
  "Source: the GitHub API (commits from your most recently pushed repos). Times are commit times in your local timezone.":
    "المصدر: GitHub API (كوميتات من آخر ريبوهات دفعت فيها). الأوقات أوقات الكوميت نفسه بتوقيتك المحلي.",
  "Source: the local tracker (active window sampled every few seconds, gaps over 30 seconds are not counted). Time while the tracker is off is missing.":
    "المصدر: التراكر المحلي (النافذة النشطة بتتاخد عينة كل كام ثانية، والفجوات اللي فوق 30 ثانية مش بتتحسب). الوقت اللي التراكر كان مقفول فيه ناقص.",
  "Other media": "ميديا تانية", "Players": "المشغلات", Player: "المشغل",
  "Titles": "العناوين", Title: "العنوان",
  "different players": "مشغلات مختلفة", "different titles": "عناوين مختلفة",
  "most playing": "أكتر تشغيل", Playing: "تشغيل", "plays counted": "تشغيلات محسوبة",
  "site names": "أسماء المواقع", "playback position": "مكان التشغيل", "video quality": "جودة الفيديو",
  "Source: the Windows media session, for any player or site that is neither Spotify nor YouTube. Under 30 seconds is a skip.":
    "المصدر: الـmedia session بتاعة ويندوز، لأي مشغل أو موقع مش سبوتيفاي ولا يوتيوب. أقل من 30 ثانية بيتحسب سكيب.",
  genre: "النوع", earnings: "الأرباح", "cover art": "صور الأغلفة",
  "watch time": "وقت المشاهدة", thumbnails: "الصور المصغرة", likes: "الإعجابات",
  stars: "النجوم", "pull request counts": "عدد الـpull requests", "lines changed": "الأسطر اللي اتغيرت",
  "idle detection": "كشف الخمول", "per-site breakdown": "تفصيل لكل موقع",
};

/** A word the backend produced, in the language on screen when the page knows it. */
export const label = (s: string): string => (current === "ar" ? AR_LABELS[s] ?? s : s);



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
