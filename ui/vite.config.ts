import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { viteSingleFile } from "vite-plugin-singlefile";

// Builds one self-contained index.html into ../assets/dashboard.html,
// which the Rust binary embeds. `npm run dev` proxies /api to a running
// `wrapped dashboard --no-open` on port 8787.
export default defineConfig({
  plugins: [react(), viteSingleFile()],
  build: { assetsInlineLimit: 100000000, outDir: "../assets", emptyOutDir: false, rollupOptions: { input: "index.html" } },
  server: { proxy: { "/api": "http://127.0.0.1:8787" } },
});
