import { defineConfig } from "@playwright/test";

// End-to-end tests drive the real Scribe executable (see e2e/harness.ts); they need no browser download.
// One app instance per spec file, steps in order: run with `npm run e2e`.
export default defineConfig({
  testDir: "e2e",
  workers: 1,
  fullyParallel: false,
  timeout: 240_000,
  expect: { timeout: 30_000 },
  // A stuck click fails while the window is still open, so the failure hook can capture it.
  use: { actionTimeout: 60_000 },
  reporter: [["list"]],
});
