// End-to-end harness: runs the real Scribe executable, isolated from the user's data, and drives its
// WebView2 window over the DevTools protocol. Synthetic letters only; nothing leaves this computer
// (the Gemini endpoint is a local stand-in).
import { chromium, type Browser, type Page } from "@playwright/test";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const EXE = process.env.SCRIBE_E2E_EXE ?? path.join(REPO, "target", "debug", "scribe-app.exe");

type Rgb = [number, number, number];
export const CREAM: Rgb = [0.94, 0.92, 0.86];
export const BLUE: Rgb = [0.78, 0.86, 0.94];

/** A minimal valid PDF: one page per entry, paper colour plus `lines` dark bars standing in for handwriting. */
export function syntheticPdf(pages: { paper: Rgb; lines: number }[]): Buffer {
  let out = "%PDF-1.4\n";
  const offsets: number[] = [];
  const obj = (body: string) => {
    offsets.push(Buffer.byteLength(out));
    out += `${offsets.length} 0 obj\n${body}\nendobj\n`;
  };
  obj("<< /Type /Catalog /Pages 2 0 R >>");
  obj(`<< /Type /Pages /Kids [${pages.map((_, i) => `${3 + 2 * i} 0 R`).join(" ")}] /Count ${pages.length} >>`);
  pages.forEach((p, i) => {
    obj(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents ${4 + 2 * i} 0 R /Resources << >> >>`);
    let content = `${p.paper.join(" ")} rg 0 0 595 842 re f\n0.08 0.08 0.25 rg\n`;
    for (let l = 0; l < p.lines; l++) content += `60 ${742 - l * 30} 475 3 re f\n`;
    obj(`<< /Length ${content.length} >>\nstream\n${content}endstream`);
  });
  const xref = Buffer.byteLength(out);
  out += `xref\n0 ${offsets.length + 1}\n0000000000 65535 f \n`;
  for (const o of offsets) out += `${String(o).padStart(10, "0")} 00000 n \n`;
  out += `trailer\n<< /Size ${offsets.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(out, "latin1");
}

/** Local stand-in for the Gemini endpoint: three lines per page image, or "OK" for the connection check. */
export async function mockGemini() {
  const requests: { url: string; key: string | undefined; images: number }[] = [];
  const server = http.createServer((req, res) => {
    let data = "";
    req.on("data", (c) => (data += c));
    req.on("end", () => {
      const parts: { inlineData?: unknown }[] = JSON.parse(data || "{}").contents?.[0]?.parts ?? [];
      const images = parts.filter((p) => p.inlineData).length;
      requests.push({ url: req.url ?? "", key: req.headers["x-goog-api-key"] as string | undefined, images });
      const pages = Array.from({ length: images }, (_, i) => ({
        page: i + 1,
        lines: [1, 2, 3].map((n) => ({ text: `Linya ${n} pahina ${i + 1}` })),
      }));
      const text = images ? JSON.stringify({ pages }) : "OK";
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ candidates: [{ content: { role: "model", parts: [{ text }] }, finishReason: "STOP" }], usageMetadata: { promptTokenCount: 100, candidatesTokenCount: 10 } }));
    });
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  return { url: `http://127.0.0.1:${(server.address() as net.AddressInfo).port}`, requests, close: () => server.close() };
}

async function freePort(): Promise<number> {
  const s = net.createServer();
  await new Promise<void>((r) => s.listen(0, "127.0.0.1", r));
  const port = (s.address() as net.AddressInfo).port;
  await new Promise((r) => s.close(r));
  return port;
}

export interface Scribe {
  page: Page;
  /** Temporary root: data/, inbox/, out/ and the app's own APPDATA and WebView2 profile. */
  tmp: string;
  data: string;
  inbox: string;
  out: string;
  /** Answers for the next native open/save dialogs, in order (paths, or null for "cancelled"). */
  dialogs: (string | null)[];
  close: () => Promise<void>;
}

/**
 * Starts the Scribe executable with its own data folder, APPDATA (restore pointer) and WebView2 profile,
 * so the user's library, settings and running Scribe are never touched.
 */
export async function launch(env: Record<string, string> = {}): Promise<Scribe> {
  if (!fs.existsSync(EXE)) throw new Error(`${EXE} not found: build it first (see package.json "e2e" scripts)`);
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "scribe-e2e-"));
  const dirs = Object.fromEntries(["data", "inbox", "out", "appdata", "webview"].map((d) => [d, path.join(tmp, d)]));
  for (const d of ["inbox", "out", "appdata"]) fs.mkdirSync(dirs[d]);
  const port = await freePort();
  const child: ChildProcess = spawn(EXE, [], {
    cwd: path.dirname(EXE),
    stdio: "ignore",
    env: {
      ...process.env,
      SCRIBE_DATA: dirs.data,
      APPDATA: dirs.appdata,
      GEMINI_API_KEY: "",
      WEBVIEW2_USER_DATA_FOLDER: dirs.webview,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
      ...env,
    },
  });
  let browser: Browser | undefined;
  const close = async () => {
    await browser?.close().catch(() => {});
    if (child.pid && child.exitCode === null) {
      const exited = new Promise((r) => child.once("exit", r));
      // Only this process tree: its WebView2 profile is its own, so no other Scribe shares these processes.
      try {
        execFileSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore" });
      } catch {
        /* already gone */
      }
      await Promise.race([exited, new Promise((r) => setTimeout(r, 10_000))]);
    }
    // Synthetic files only. Stored originals are read-only and the data folder's ACL is restricted, so
    // fall back to rd, and never fail a run over cleanup.
    try {
      fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
    } catch {
      try {
        execFileSync("cmd", ["/c", `attrib -R "${tmp}\\*" /S /D & rd /s /q "${tmp}"`], { stdio: "ignore" });
      } catch {
        /* reported below */
      }
      if (fs.existsSync(tmp)) console.warn(`could not remove the test folder ${tmp}`);
    }
  };
  try {
    const deadline = Date.now() + 60_000;
    for (;;) {
      if (child.exitCode !== null) throw new Error(`Scribe exited with code ${child.exitCode}`);
      try {
        browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
        break;
      } catch (e) {
        if (Date.now() > deadline) throw e;
        await new Promise((r) => setTimeout(r, 500));
      }
    }
    let page: Page | undefined;
    while (!page && Date.now() < deadline) {
      page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().startsWith("http://tauri.localhost"));
      if (!page) await new Promise((r) => setTimeout(r, 250));
    }
    if (!page) throw new Error("Scribe's window did not appear");
    const dialogs: (string | null)[] = [];
    // Native file dialogs cannot be scripted: answer their IPC calls (http://ipc.localhost/plugin:dialog|open
    // and |save) from the queue. Every other command reaches the real backend.
    const cors = { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Headers": "*", "Access-Control-Expose-Headers": "Tauri-Response" };
    await page.route(
      (url) => url.hostname === "ipc.localhost" && /^\/plugin:dialog\|(open|save)$/.test(decodeURIComponent(url.pathname)),
      async (route) => {
        if (route.request().method() === "OPTIONS") return route.fulfill({ status: 204, headers: cors });
        if (!dialogs.length) throw new Error(`unexpected dialog: ${route.request().url()}`);
        await route.fulfill({ status: 200, headers: { ...cors, "Content-Type": "application/json", "Tauri-Response": "ok" }, body: JSON.stringify(dialogs.shift()) });
      },
    );
    await page.waitForSelector(".brand");
    return { page, tmp, data: dirs.data, inbox: dirs.inbox, out: dirs.out, dialogs, close };
  } catch (e) {
    await close();
    throw e;
  }
}

/** Waits until a file exists (exports and backups are written by the backend). */
export async function waitForFile(file: string, timeout = 30_000) {
  const deadline = Date.now() + timeout;
  while (!fs.existsSync(file)) {
    if (Date.now() > deadline) throw new Error(`${file} was not written`);
    await new Promise((r) => setTimeout(r, 200));
  }
}
