import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import tailwindcss from "@tailwindcss/vite";

/**
 * The desktop app serves loadout's API on this port (Settings → Web UI). The
 * dev server proxies it so a browser on the Vite URL — including the devyard
 * one — talks to the same server the desktop window does.
 */
const WEB_UI_PORT = 1421;

export default defineConfig({
  plugins: [solid(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    proxy: {
      "/api": { target: `http://127.0.0.1:${WEB_UI_PORT}`, changeOrigin: true },
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: { target: "safari15", outDir: "dist" },
});
