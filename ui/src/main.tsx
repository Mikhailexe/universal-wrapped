import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { applyTheme } from "./Print";
import { loadSettings } from "./settings";
import { initLocale } from "./i18n";

/* The stored preferences land before the first paint, so the app opens the way it was left. */
loadSettings().then(() => {
  initLocale();
  applyTheme();
  createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>
  );
});
