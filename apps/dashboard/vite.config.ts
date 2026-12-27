import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  base: "./",
  plugins: [react(), tailwindcss()],
  // No data: URLs and no inline scripts, so the binary can serve a strict CSP.
  build: { assetsInlineLimit: 0, modulePreload: { polyfill: false }, target: "es2022" },
  server: { proxy: { "/api": "http://127.0.0.1:4811" } },
  test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}"] },
});
