// End-to-end test of the production build (directive Amendment 1, M12): offline transcription with the
// embedded model, review, export, backup and restore, and no Studio tools. Synthetic letters only.
// Build first: `npm run e2e:production` does both.
import { expect, test } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { CREAM, launch, syntheticPdf, waitForFile, type Scribe } from "./harness";

test.describe.configure({ mode: "serial" });

let app: Scribe;
test.beforeAll(async () => {
  app = await launch();
});
test.afterAll(async () => {
  await app?.close();
});

test("is the production app: Letters and Settings only, no cloud or Studio commands", async () => {
  const { page } = app;
  await expect(page.locator(".brand")).toContainText("Scribe");
  await expect(page.locator(".brand")).not.toContainText("Studio");
  await expect(page.getByRole("navigation", { name: "Sections" }).getByRole("button")).toHaveText(["Letters", "Settings"]);
  await expect(page.getByText("Local only")).toBeVisible();
  const reply = await page.evaluate(() =>
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    (window as any).__TAURI_INTERNALS__.invoke("teacher_settings").then(
      () => "answered",
      (e: unknown) => String(e),
    ),
  );
  expect(reply, "the production backend has no teacher command").toMatch(/not found/i);
});

test("imports a folder and approves the proposed letter", async () => {
  const { page } = app;
  fs.writeFileSync(path.join(app.inbox, "A.pdf"), syntheticPdf([{ paper: CREAM, lines: 3 }]));
  app.dialogs.push(app.inbox);
  await page.locator(".topbar").getByRole("button", { name: "Import folder…" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Import 1 file(s)" }).click();
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(page.locator(".letter-item")).toHaveCount(1);
  await page.getByRole("button", { name: "Approve boundaries" }).click();
  await expect(page.getByRole("button", { name: "Revoke approval" })).toBeVisible();
  await expect(page.locator(".topbar").getByRole("button", { name: /Antigravity|Gemini/ })).toHaveCount(0);
});

test("transcribes offline with the embedded model, and the dialog can be closed", async () => {
  const { page } = app;
  await page.locator(".topbar").getByRole("button", { name: "Transcribe locally (1)" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.locator(".inline-warn")).toContainText("Built-in base model");
  await expect(dialog.getByText(/Transcribed 1 letter\(s\), 1 page, \d+ lines?/)).toBeVisible({ timeout: 180_000 });
  // Regression: a one-line warning once widened the dialog and pushed Done off-screen.
  const done = dialog.getByRole("button", { name: "Done" });
  await expect(done).toBeInViewport();
  const modal = await dialog.locator(".modal").boundingBox();
  const width = await page.evaluate(() => window.innerWidth);
  expect(modal!.x + modal!.width).toBeLessThanOrEqual(width);
  await done.click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator(".letter-item").first()).toContainText("Draft");
});

test("a reviewer corrects the draft, then exports it", async () => {
  const { page } = app;
  await page.getByRole("tab", { name: "Transcript" }).click();
  await expect(page.locator(".revision-bar select").first()).toContainText("Local model (builtin-trocr-base-handwritten)");
  await expect(page.getByText(/EXPERIMENTAL model, not approved for production/)).toBeVisible();
  await page.getByLabel("Page 1, line 1").fill("Mahal kong Ina,");
  await page.getByRole("button", { name: "Save as corrected" }).click();
  await expect(page.locator(".letter-item").first()).toContainText("Corrected");

  for (const ext of ["txt", "docx", "pdf", "json"]) {
    const file = path.join(app.out, `letter.${ext}`);
    app.dialogs.push(file);
    await page.getByRole("button", { name: "Export…" }).click();
    await waitForFile(file);
  }
  expect(fs.readFileSync(path.join(app.out, "letter.txt"), "utf8")).toContain("Mahal kong Ina,");

  await page.getByRole("searchbox", { name: "Search letters" }).fill("Mahal kong");
  await expect(page.locator(".letter-item")).toHaveCount(1);
  await page.getByRole("searchbox", { name: "Search letters" }).fill("zzzz");
  await expect(page.locator(".letter-item")).toHaveCount(0);
  await page.getByRole("searchbox", { name: "Search letters" }).fill("");
});

test("settings: library CSV, storage, backup, verify and restore, without cloud settings", async () => {
  const { page } = app;
  await page.getByRole("navigation", { name: "Sections" }).getByRole("button", { name: "Settings" }).click();
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
  await expect(page.getByText("Cloud reference transcription")).toHaveCount(0);

  const csv = path.join(app.out, "library.csv");
  app.dialogs.push(csv);
  await page.getByRole("button", { name: "Export library CSV…" }).click();
  await waitForFile(csv);

  await page.getByRole("button", { name: "Clear render cache" }).click();

  const backups = path.join(app.tmp, "backups");
  fs.mkdirSync(backups);
  app.dialogs.push(backups);
  await page.getByRole("button", { name: "Back up now…" }).click();
  await expect(page.getByText(/Backup saved:/)).toBeVisible();
  const backup = path.join(backups, fs.readdirSync(backups)[0]);

  app.dialogs.push(backup);
  await page.getByRole("button", { name: "Verify a backup…" }).click();
  await expect(page.getByText(/Backup is intact/)).toBeVisible();

  const restored = path.join(app.tmp, "restored");
  fs.mkdirSync(restored);
  app.dialogs.push(backup, restored);
  await page.getByRole("button", { name: "Restore…" }).click();
  await expect(page.getByText(/Restored and verified into/)).toBeVisible();
  // The "use this folder next time" pointer went to the test's own APPDATA, not the user's.
  expect(fs.readFileSync(path.join(app.tmp, "appdata", "Scribe", "data-root.txt"), "utf8").trim()).toBe(restored);
});
