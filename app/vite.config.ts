import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig(({ mode }) => ({
  plugins: [react()],
  clearScreen: false,
  server: { host: "127.0.0.1", port: 17430, strictPort: true },
  build: { target: "es2022" },
  // Scribe Studio unless built with `--mode production-app` (directive Amendment 1, M12): the
  // production UI then drops the Studio views, whose commands its backend does not have.
  define: { __STUDIO__: JSON.stringify(mode !== "production-app") },
}));
