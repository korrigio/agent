import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  // The address in src-tauri/tauri.conf.json.
  server: { port: 1430, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  // The rules in src-tauri/tauri.conf.json refuse files inside other files, and Vite would put small fonts there.
  build: { assetsInlineLimit: 0 },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    setupFiles: ["src/testSetup.ts"],
  },
});
