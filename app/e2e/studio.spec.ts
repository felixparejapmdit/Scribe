// End-to-end test of Scribe Studio: import, segmentation review, cloud settings, the Antigravity exchange,
// a Gemini batch (against a local stand-in: nothing leaves this computer), local transcription with the
// built-in model, review, export, dataset snapshot, model registry, backup. Synthetic letters only.
// Build first: `npm run e2e:studio` does both.
import { expect, test } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";
import { BLUE, CREAM, launch, mockGemini, syntheticPdf, waitForFile, type Scribe } from "./harness";

test.describe.configure({ mode: "serial" });

let app: Scribe;
let gemini: Awaited<ReturnType<typeof mockGemini>>;
test.beforeAll(async () => {
  gemini = await mockGemini();
  app = await launch({ GEMINI_API_KEY: "e2e-test-key" });
});
test.afterAll(async () => {
  await app?.close();
  gemini?.close();
});
// Evidence for intermittent failures (the import step once timed out): what the window showed.
test.afterEach(async ({}, info) => {
  if (info.status === info.expectedStatus || !app?.page) return;
  await info.attach("window.png", { body: await app.page.screenshot(), contentType: "image/png" }).catch(() => {});
  const dialogs = await app.page.getByRole("dialog").allInnerTexts().catch((e) => [String(e)]);
  await info.attach("dialogs.json", { body: JSON.stringify(dialogs, null, 2), contentType: "application/json" });
});

const nav = (name: string) => app.page.getByRole("navigation", { name: "Sections" }).getByRole("button", { name });
const topbar = () => app.page.locator(".topbar");
const letters = () => app.page.locator(".letter-item");
// Held-out test letters carry a "Test" badge and never get machine drafts.
const untranscribed = () => letters().filter({ hasNotText: /Draft|Verified|Corrected|Test/ });
const heldOut = () => letters().filter({ has: app.page.locator(".badge", { hasText: /^Test$/ }) });
const showTranscript = () => app.page.getByRole("tab", { name: "Transcript" }).click();

/** The result dialog's Done button must be on screen (regression: it was once pushed off to the right). */
async function closeResultDialog() {
  const dialog = app.page.getByRole("dialog");
  const done = dialog.getByRole("button", { name: "Done" });
  await expect(done).toBeInViewport();
  const box = await dialog.locator(".modal").boundingBox();
  expect(box!.x + box!.width).toBeLessThanOrEqual(await app.page.evaluate(() => window.innerWidth));
  await done.click();
  await expect(dialog).toHaveCount(0);
}

test("is Scribe Studio with every section", async () => {
  const { page } = app;
  await expect(page.locator(".brand")).toContainText("Scribe Studio");
  await expect(page.getByRole("navigation", { name: "Sections" }).getByRole("button")).toHaveText(["Letters", "Dataset", "Models", "Settings"]);
  await expect(page.getByText("Local only")).toBeVisible();
});

test("imports four letters, rotates and undoes, approves boundaries", async () => {
  const { page } = app;
  fs.writeFileSync(path.join(app.inbox, "A.pdf"), syntheticPdf([{ paper: CREAM, lines: 3 }]));
  fs.writeFileSync(path.join(app.inbox, "B.pdf"), syntheticPdf([{ paper: BLUE, lines: 3 }]));
  fs.writeFileSync(path.join(app.inbox, "C.pdf"), syntheticPdf([{ paper: CREAM, lines: 4 }]));
  fs.writeFileSync(path.join(app.inbox, "D.pdf"), syntheticPdf([{ paper: BLUE, lines: 4 }]));
  app.dialogs.push(app.inbox);
  await topbar().getByRole("button", { name: "Import folder…" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Import 4 file(s)" }).click();
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(letters()).toHaveCount(4);

  await letters().first().click();
  await page.getByRole("button", { name: "Rotate right" }).first().click();
  const undo = topbar().getByRole("button", { name: /^Undo/ });
  await expect(undo).toBeEnabled();
  await undo.click();
  await expect(undo).toBeDisabled();

  for (let i = 0; i < 4; i++) {
    await letters().nth(i).click();
    await page.getByRole("button", { name: "Approve boundaries" }).click();
    await expect(page.getByRole("button", { name: "Revoke approval" })).toBeVisible();
  }
  await expect(page.getByRole("tab", { name: /Approved/ })).toContainText("4");
  // The split rule is deterministic, so one of these synthetic letters is a future test letter.
  await expect(heldOut()).toHaveCount(1);
});

test("settings: enable cloud transfers against a local Gemini stand-in", async () => {
  const { page } = app;
  await nav("Settings").click();
  await expect(page.getByRole("heading", { name: "Gemini transcription (cloud)" })).toBeVisible();
  await expect(page.getByText(/GEMINI_API_KEY environment variable/)).toBeVisible();
  await page.getByRole("checkbox", { name: /Allow sending approved letters/ }).check();
  await page.getByLabel("Endpoint base URL").fill(gemini.url);
  await page.getByLabel("Attempts per letter").fill("1");
  await page.getByRole("button", { name: "Save cloud settings" }).click();
  await expect(page.getByText("Cloud settings saved.")).toBeVisible();
  await page.getByRole("button", { name: "Check connection (no letter sent)" }).click();
  await expect(page.getByText(/Connection works/)).toBeVisible();
  expect(gemini.requests).toEqual([expect.objectContaining({ images: 0, key: "e2e-test-key" })]);
  await expect(topbar().getByText("Gemini enabled")).toBeVisible();
});

test("Antigravity: authorized export, then results import as raw drafts", async () => {
  const { page } = app;
  await nav("Letters").click();
  await topbar().getByRole("button", { name: "Antigravity export (4)…" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading", { name: "Not included (1)" })).toBeVisible();
  await expect(dialog.getByText(/held back for the test set/)).toBeVisible();
  await dialog.getByRole("checkbox", { name: /I confirm these letters may be processed/ }).check();
  await dialog.getByRole("button", { name: "Export 3 letter(s)" }).click();
  await expect(dialog.getByText(/Exported 3 letter\(s\)/)).toBeVisible();
  const dir = (await dialog.locator("p.mono").textContent())!.trim();
  await closeResultDialog();

  // Antigravity's part, done here by the test: write transcripts.json for one letter.
  const manifest = JSON.parse(fs.readFileSync(path.join(dir, "manifest.json"), "utf8"));
  expect(manifest.format).toBe("scribe-exchange/1");
  expect(fs.readFileSync(path.join(dir, "INSTRUCTIONS.md"), "utf8")).toContain("scribe-exchange-result/1");
  const first = manifest.letters[0];
  const pages = first.pages.map((p: { page: number; lines: unknown[] }) => ({
    page: p.page,
    lines: Array.from({ length: Math.max(1, p.lines.length) }, (_, i) => ({ text: `Antigravity linya ${i + 1}`, uncertain: [] })),
  }));
  const result = { format: "scribe-exchange-result/1", batch: manifest.batch, tool: "Antigravity Desktop", model: "e2e-model", letters: [{ letter: first.letter, version: first.version, pages, notes: "" }] };
  fs.writeFileSync(path.join(dir, "transcripts.json"), JSON.stringify(result, null, 2));

  await nav("Dataset").click();
  app.dialogs.push(dir);
  await page.getByRole("button", { name: "Import Antigravity results…" }).click();
  await expect(page.getByText(/imported 1 draft\(s\) \(model as reported: e2e-model\)/)).toBeVisible();
  await expect(page.getByText(/not yet in the results 2/)).toBeVisible();

  await nav("Letters").click();
  await letters().filter({ hasText: "Draft" }).click();
  await showTranscript();
  await expect(page.locator(".revision-bar select").first()).toContainText("Cloud teacher (antigravity: e2e-model)");
  await expect(page.getByText(/Antigravity Desktop draft/)).toBeVisible();
  await page.getByRole("button", { name: "Mark verified" }).click();
  await expect(letters().filter({ hasText: "Verified" })).toHaveCount(1);
});

test("held-out test letter: told to type it blind first, Gemini still offered", async () => {
  const { page } = app;
  await nav("Letters").click();
  await heldOut().click();
  await showTranscript();
  await expect(page.getByText(/Held-out test letter: type it manually first/)).toBeVisible();
  const panel = page.getByRole("region", { name: "Transcript" });
  await expect(panel.getByRole("button", { name: "Type it manually" })).toBeVisible();
  await expect(panel.getByRole("button", { name: "Transcribe with Gemini…" })).toBeVisible();
});

test("Gemini: one authorized letter through the local stand-in", async () => {
  const { page } = app;
  await untranscribed().first().click();
  await showTranscript();
  await page.getByRole("button", { name: "Transcribe with Gemini…" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText(gemini.url)).toBeVisible();
  await dialog.getByRole("checkbox", { name: /I confirm these letters may be sent/ }).check();
  await dialog.getByRole("button", { name: "Send 1 letter(s)" }).click();
  await expect(dialog.getByText(/Transcribed\s*1/)).toBeVisible();
  await closeResultDialog();
  await expect(page.locator(".revision-bar select").first()).toContainText(/Cloud teacher \(gemini-/);
  expect(gemini.requests.at(-1)).toEqual(expect.objectContaining({ images: 1, key: "e2e-test-key" }));
});

test("local transcription with the built-in model, then a correction", async () => {
  const { page } = app;
  const name = (await untranscribed().first().locator(".letter-sub").textContent())!;
  // The built-in model reads English handwriting only: it is offered only after opting in.
  await expect(topbar().getByRole("button", { name: /Transcribe locally/ })).toHaveCount(0);
  await nav("Settings").click();
  await page.getByRole("checkbox", { name: /experimental built-in model/ }).check();
  await nav("Letters").click();
  // The untranscribed letter and the held-out test letter (an AI draft takes it out of the test set).
  await topbar().getByRole("button", { name: "Transcribe locally (2)" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.locator(".inline-warn")).toContainText("Built-in base model");
  await expect(dialog.getByText(/Transcribed 2 letter\(s\), 2 pages, \d+ lines?/)).toBeVisible({ timeout: 180_000 });
  await closeResultDialog();

  await letters().filter({ hasText: name }).click();
  await showTranscript();
  await expect(page.locator(".revision-bar select").first()).toContainText("Local model (builtin-trocr-base-handwritten)");
  await page.getByLabel("Page 1, line 1").fill("Mahal kong Ina,");
  await page.getByRole("button", { name: "Save as corrected" }).click();
  await expect(letters().filter({ hasText: "Corrected" })).toHaveCount(1);

  const file = path.join(app.out, "corrected.txt");
  app.dialogs.push(file);
  await page.getByRole("button", { name: "Export…" }).click();
  await waitForFile(file);
  expect(fs.readFileSync(file, "utf8")).toContain("Mahal kong Ina,");

  await page.getByRole("searchbox", { name: "Search letters" }).fill("Mahal kong");
  await expect(letters()).toHaveCount(1);
  await page.getByRole("searchbox", { name: "Search letters" }).fill("");
  await expect(letters()).toHaveCount(4);
});

test("dataset: status and an immutable snapshot", async () => {
  const { page } = app;
  await nav("Dataset").click();
  await expect(page.getByText("human verified")).toBeVisible();
  await page.getByRole("button", { name: "Create snapshot" }).click();
  await expect(page.getByRole("cell", { name: "v0001" })).toBeVisible();
});

test("models: the built-in model is listed after its first use", async () => {
  const { page } = app;
  await nav("Models").click();
  await expect(page.getByRole("heading", { name: "Models" })).toBeVisible();
  await expect(page.getByText(/Built-in:/)).toContainText("builtin-trocr-base-handwritten");
});

test("settings: library CSV and a verified backup", async () => {
  const { page } = app;
  await nav("Settings").click();
  const csv = path.join(app.out, "library.csv");
  app.dialogs.push(csv);
  await page.getByRole("button", { name: "Export library CSV…" }).click();
  await waitForFile(csv);

  const backups = path.join(app.tmp, "backups");
  fs.mkdirSync(backups);
  app.dialogs.push(backups);
  await page.getByRole("button", { name: "Back up now…" }).click();
  await expect(page.getByText(/Backup saved:/)).toBeVisible();
  app.dialogs.push(path.join(backups, fs.readdirSync(backups)[0]));
  await page.getByRole("button", { name: "Verify a backup…" }).click();
  await expect(page.getByText(/Backup is intact/)).toBeVisible();
});
