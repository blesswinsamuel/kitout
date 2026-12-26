import path from "node:path";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

/**
 * The desktop app serves kitout's API on this port (Settings → Web UI). The
 * dev server proxies it so a browser on the Vite URL — including the devyard
 * one — talks to the same server the desktop window does.
 */
const WEB_UI_PORT = 1421;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "./src"),
    },
  },
  clearScreen: false,
  server: {
    // Bind IPv4 loopback explicitly: devyard proxies to 127.0.0.1, while Vite's
    // default "localhost" binds [::1] only and would leave the devyard URL 502.
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    // devyard serves this dev server under its own domain and forwards Host.
    allowedHosts: [".dev.bless.win"],
    proxy: {
      "/api": { target: `http://127.0.0.1:${WEB_UI_PORT}`, changeOrigin: true },
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: { target: "safari15", outDir: "dist" },
});
