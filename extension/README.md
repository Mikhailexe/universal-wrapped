# Universal Wrapped site tracker (browser extension)

This small extension tells the local Universal Wrapped app which website you have in front, so the app can show time per site. It is one folder of plain files: no build step, no dependencies, nothing to install with npm.

It reads the address and title of the tab you are looking at and sends them to `127.0.0.1` only. There is no other network call in it: no analytics, no server, no accounts.

## Install in a Chromium-based browser
Works in Chrome, Edge, Brave, Vivaldi, Opera, Chromium and other Chromium forks.

1. Open the extensions page of your browser:
   - Chrome / Chromium / Brave / Vivaldi / Opera: type `chrome://extensions` (Brave also accepts `brave://extensions`, Vivaldi `vivaldi://extensions`)
   - Edge: `edge://extensions`
   - Or: menu (three dots) > Extensions > Manage extensions.
2. Turn on **Developer mode** (a toggle in the top-right corner; in Edge it is in the left sidebar).
   - **If there is no Developer mode toggle**, this browser is managed by an organization policy that blocks unpacked extensions. It cannot be installed there. Use a browser or profile that is not managed, or ask whoever manages the machine.
3. Click **Load unpacked** and pick this folder (the one with `manifest.json` in it).
4. Pin the extension (puzzle-piece icon > pin), then click its icon. It should say **Connected to the app on port NNNN**.
   - "Not connected" means the Universal Wrapped desktop app is not running. Start it and press **Check now**.
   - The app takes the first free port in 8787-8800, which is exactly the range this extension looks at, so there is normally nothing to type. The app shows the port it is on, on its Data page; if that ever reads outside the range (only when every port in it is busy), type that number in the box and press **Save port**.

You install it once per browser profile. After a browser update it keeps working; after reloading the extension the app finds it again on its own.

## What it does not do
- It does not read page contents, only the address and title.
- It does not send anything off this computer.
- It does not track browser-internal pages (`chrome://`, `edge://`, new tab, local files) or `localhost`: those are skipped before anything is sent.

## If it stops working
- The app shows a new port and the extension still has an old one saved: open the extension and press **Check now**, or clear the port box and press **Save port**.
- The extension was reloaded or updated: nothing to do, it reconnects.
- A future browser change to extensions (a new manifest version) would need a code change in `manifest.json` and `background.js`. Nothing in a website's design can break it.
