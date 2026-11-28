import { invoke } from "@tauri-apps/api/core";

// Mirrors scribe-core's serialized types (library.rs, ingest.rs, render.rs).
export interface Crop {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

export interface PageView {
  page_id: string;
  rotation: number;
  crop: Crop | null;
  source_name: string;
  page_number: number;
  blank: boolean;
}

export interface LetterView {
  id: string;
  origin: string;
  split_from: string | null;
  version: number;
  approved: boolean;
  confidence: number | null;
  needs_attention: boolean;
  reasons: string[];
  pages: PageView[];
}

export interface SourceView {
  id: string;
  name: string;
  kind: string;
  pages: number;
  byte_size: number;
  imported_at: string;
}

export interface Library {
  sources: SourceView[];
  letters: LetterView[];
  undo: string | null;
}

export type ScanStatus = "new" | "already_imported" | "duplicate_in_folder" | "rejected";

export interface ScanFile {
  path: string;
  name: string;
  size: number;
  status: ScanStatus;
  note: string | null;
}

export interface ScanPreview {
  folder: string;
  files: ScanFile[];
  new_count: number;
  new_bytes: number;
}

export interface ImportReport {
  imported: { source_id: string; name: string; pages: number; letters: number }[];
  skipped: { name: string; reason: string }[];
}

export interface Progress {
  done: number;
  total: number;
  current: string;
}

export const api = {
  info: () => invoke<{ data_root: string }>("info"),
  library: () => invoke<Library>("get_library"),
  scanFolder: (folder: string) => invoke<ScanPreview>("scan_folder", { folder }),
  importScanned: () => invoke<ImportReport>("import_scanned"),
  cancelImport: () => invoke<void>("cancel_import"),
  split: (letter: string, at: number) => invoke<Library>("split", { letter, at }),
  merge: (letters: string[]) => invoke<Library>("merge", { letters }),
  movePages: (from: string, pages: string[], to: string, index: number) =>
    invoke<Library>("move_pages", { from, pages, to, index }),
  reorder: (letter: string, order: string[]) => invoke<Library>("reorder", { letter, order }),
  rotate: (letter: string, page: string, rotation: number) => invoke<Library>("rotate", { letter, page, rotation }),
  crop: (letter: string, page: string, crop: Crop | null) => invoke<Library>("crop", { letter, page, crop }),
  approve: (letter: string, approved: boolean) => invoke<Library>("approve", { letter, approved }),
  undo: () => invoke<Library>("undo"),
};

// WebView2 on Windows exposes custom protocols as http://<scheme>.localhost.
const BASE = navigator.userAgent.includes("Windows") ? "http://scribe.localhost" : "scribe://localhost";

export function pageUrl(p: Pick<PageView, "page_id" | "rotation" | "crop">, width: 200 | 400 | 1000 | 1600, withCrop = true) {
  let url = `${BASE}/page/${p.page_id}?w=${width}&rot=${p.rotation}`;
  if (withCrop && p.crop) {
    url += `&crop=${[p.crop.x0, p.crop.y0, p.crop.x1, p.crop.y1].map((n) => n.toFixed(4)).join(",")}`;
  }
  return url;
}

export function formatBytes(n: number) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(0)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}

export function errorText(e: unknown) {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
