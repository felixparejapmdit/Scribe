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
  /** Straightening correction, clockwise degrees (applied after crop). */
  skew: number;
  /** Perspective straightening: [relative height, extra degrees] points (empty = plain rotation). */
  tilt_profile: [number, number][];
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
  /** [origin, review_status] of the newest transcript that applies to the current pages. */
  transcript: [string, string] | null;
  /** Versions with the same pages; their transcripts still apply. */
  text_versions: number[];
  /** No human reference and no cloud draft awaiting review (unverified local drafts do not count). */
  needs_reference: boolean;
  /** Studio: the dataset split the letter has or will get; "test" letters get no AI drafts. */
  split: string | null;
}

export interface TeacherConfig {
  base_url: string;
  model: string;
  timeout_secs: number;
  max_attempts: number;
  backoff_ms: number;
}

export interface TeacherSettings {
  enabled: boolean;
  config: TeacherConfig;
  endpoint: string;
  key_source: string | null;
}

export interface Blocked {
  letter_id: string;
  reason: string;
}

export interface Estimate {
  endpoint: string;
  model: string;
  eligible: string[];
  blocked: Blocked[];
  pages: number;
  estimated_input_tokens: number;
}

export interface RunReport {
  transcribed: string[];
  skipped: Blocked[];
  failed: Blocked[];
}

export interface Line {
  text: string;
  uncertain?: string[];
}

export interface PageText {
  page_id: string;
  lines: Line[];
}

export interface Transcript {
  pages: PageText[];
}

export type ReviewStatus = "raw" | "verified" | "corrected" | "rejected" | "ambiguous";

export interface TranscriptRecord {
  id: number;
  letter_id: string;
  letter_version: number;
  origin: "teacher" | "student" | "human";
  teacher_run_id: number | null;
  model_id: string | null;
  parent_id: number | null;
  transcript: Transcript;
  review_status: ReviewStatus;
  reviewer: string | null;
  note: string | null;
  created_at: string;
}

export interface RunSummary {
  id: number;
  letter_id: string;
  model: string;
  status: "ok" | "failed";
  attempts: number;
  http_status: number | null;
  error: string | null;
  input_tokens: number | null;
  output_tokens: number | null;
  finished_at: string;
}

export interface LetterTranscripts {
  history: TranscriptRecord[];
  /** Cloud teacher runs (Studio builds only). */
  runs?: RunSummary[];
}

/** Antigravity Desktop exchange (Studio only, directive Amendment 1). */
export interface ExportSummary {
  batch: string;
  dir: string;
  letters: number;
  pages: number;
  lines: number;
}

export interface ExchangeImportReport {
  batch: string;
  file_sha256: string;
  model: string;
  imported: string[];
  skipped: Blocked[];
  failed: Blocked[];
  missing: string[];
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

export interface LetterMeta {
  writer_group: string | null;
  categories: Record<string, string>;
  training_allowed: boolean;
  split: string | null;
}

export type Band = [number, number];

export interface Layout {
  bands: Band[];
  source: "auto" | "human";
  created_by: string | null;
}

export interface Exclusion {
  letter_id: string;
  page_id: string | null;
  line: number | null;
  reason: string;
}

export interface SnapshotSummary {
  version: number;
  dir: string;
  manifest_sha256: string;
  letters: Record<string, number>;
  samples: Record<string, number>;
  duplicates_skipped: number;
  excluded: Exclusion[];
  created_at: string;
}

export interface DatasetStatus {
  letters: number;
  approved: number;
  no_transcript: number;
  machine_draft_only: number;
  human_verified: number;
  rejected_or_ambiguous: number;
  training_allowed: number;
  splits: Record<string, number>;
  snapshots: SnapshotSummary[];
}

export interface Rates {
  cer: number;
  wer: number;
  exact: number;
  n: number;
}

export interface SideBySide {
  student: Rates | null;
  teacher: Rates | null;
  previous: Rates | null;
}

export interface GraduationConfig {
  max_cer: number;
  max_wer: number;
  require_teacher_baseline: boolean;
  teacher_margin: number;
  max_category_regression: number;
  min_test_letters: number;
  min_test_lines: number;
}

export interface GraduationReport {
  model_id: string;
  previous_model: string | null;
  normalization: string;
  config: GraduationConfig;
  test_letters: number;
  test_lines: number;
  strict: SideBySide;
  normalized: SideBySide;
  teacher_coverage: [number, number];
  by_letter: [string, number | null, number | null][];
  by_category: Record<string, SideBySide>;
  synthetic_data: boolean;
  checks: { name: string; passed: boolean; detail: string }[];
  passed: boolean;
  created_at: string;
}

export interface ModelSummary {
  id: string;
  status: "candidate" | "approved" | "rejected";
  active: boolean;
  synthetic_data: boolean;
  base: string;
  snapshot_sha256: string;
  registered_at: string;
  training: Record<string, unknown>;
  latest_report: GraduationReport | null;
}

export interface ModelsOverview {
  models: ModelSummary[];
  active: string | null;
  /** The model shipped with Scribe, if installed; used (experimental only) while no model is active. */
  builtin: string | null;
  config: GraduationConfig;
}

export interface InferenceReport {
  model_id: string;
  experimental: boolean;
  transcribed: string[];
  failed: [string, string][];
  cancelled: number;
  pages: number;
  lines: number;
  seconds: number;
}

export interface TrainOptions {
  epochs: number;
  batch: number;
  accum: number;
  lr: number;
  train_encoder: boolean;
  max_steps: number;
}

export interface TrainingRun {
  id: number;
  snapshot_version: number;
  out_dir: string;
  log_path: string;
  options: TrainOptions;
  status: "running" | "completed" | "failed" | "cancelled" | "interrupted";
  exit_code: number | null;
  model_id: string | null;
  started_by: string;
  started_at: string;
  finished_at: string | null;
  summary: Record<string, unknown> | null;
  log_tail: string;
}

export interface Usage {
  categories: [string, number][];
  total: number;
  budget: number;
  free: number;
  reserve: number;
  warnings: string[];
}

export interface BackupSummary {
  dir: string;
  files: number;
  bytes: number;
  warning: string | null;
}

export const api = {
  info: () => invoke<{ data_root: string; user: string }>("info"),
  teacherSettings: () => invoke<TeacherSettings>("teacher_settings"),
  saveTeacherSettings: (enabled: boolean, config: TeacherConfig) =>
    invoke<TeacherSettings>("save_teacher_settings", { enabled, config }),
  saveApiKey: (key: string) => invoke<TeacherSettings>("save_api_key", { key }),
  teacherEstimate: (letters: string[], includeTest: boolean) =>
    invoke<Estimate>("teacher_estimate", { letters, includeTest }),
  teacherRun: (letters: string[], purpose: string, grantedBy: string, includeTest: boolean) =>
    invoke<RunReport>("teacher_run", { letters, purpose, grantedBy, includeTest }),
  cancelTeacher: () => invoke<void>("cancel_teacher"),
  checkTeacherConnection: (config: TeacherConfig) => invoke<string>("check_teacher_connection", { config }),
  /** Like teacherEstimate, but future test letters are held back too (their references are typed blind). */
  exchangeEstimate: (letters: string[], includeTest: boolean) => invoke<Estimate>("exchange_estimate", { letters, includeTest }),
  exchangeExport: (letters: string[], purpose: string, grantedBy: string, includeTest: boolean) =>
    invoke<ExportSummary>("exchange_export", { letters, purpose, grantedBy, includeTest }),
  exchangeImport: (dir: string) => invoke<ExchangeImportReport>("exchange_import", { dir }),
  localModels: () => invoke<{ active: string | null; builtin: string | null }>("local_models"),
  letterTranscripts: (letter: string) => invoke<LetterTranscripts>("letter_transcripts", { letter }),
  reviewTranscript: (letter: string, parent: number, transcript: Transcript, status: ReviewStatus, reviewer: string, note: string | null) =>
    invoke<LetterTranscripts>("review_transcript", { letter, parent, transcript, status, reviewer, note }),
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
  straighten: (letter: string, pages: string[] | null) => invoke<Library>("straighten", { letter, pages }),
  setSkew: (letter: string, page: string, degrees: number) => invoke<Library>("set_skew", { letter, page, degrees }),
  approve: (letter: string, approved: boolean) => invoke<Library>("approve", { letter, approved }),
  undo: () => invoke<Library>("undo"),
  letterMeta: (letter: string) => invoke<LetterMeta>("letter_meta", { letter }),
  saveLetterMeta: (letter: string, meta: LetterMeta, by: string) => invoke<LetterMeta>("save_letter_meta", { letter, meta, by }),
  lineLayout: (letter: string, page: string) => invoke<Layout>("line_layout", { letter, page }),
  detectLines: (letter: string, page: string) => invoke<Band[]>("detect_lines", { letter, page }),
  saveLineLayout: (letter: string, page: string, bands: Band[], by: string) => invoke<Layout>("save_line_layout", { letter, page, bands, by }),
  manualTranscript: (letter: string, transcript: Transcript, reviewer: string) =>
    invoke<LetterTranscripts>("manual_transcript", { letter, transcript, reviewer }),
  datasetStatus: () => invoke<DatasetStatus>("dataset_status"),
  createSnapshot: (by: string) => invoke<DatasetStatus>("create_snapshot", { by }),
  modelsOverview: () => invoke<ModelsOverview>("models_overview"),
  registerModel: (dir: string, by: string) => invoke<ModelsOverview>("register_model", { dir, by }),
  saveGraduationConfig: (config: GraduationConfig) => invoke<ModelsOverview>("save_graduation_config", { config }),
  graduateModel: (id: string, by: string) => invoke<GraduationReport>("graduate_model", { id, by }),
  approveModel: (id: string, by: string) => invoke<ModelsOverview>("approve_model", { id, by }),
  rejectModel: (id: string, by: string, note: string) => invoke<ModelsOverview>("reject_model", { id, by, note }),
  rollbackModel: (by: string) => invoke<ModelsOverview>("rollback_model", { by }),
  localTranscribe: (letters: string[], model: string | null, experimental: boolean) =>
    invoke<InferenceReport>("local_transcribe", { letters, model, experimental }),
  cancelLocal: () => invoke<void>("cancel_local"),
  testLetterIds: () => invoke<string[]>("test_letter_ids"),
  trainingRuns: () => invoke<TrainingRun[]>("training_runs"),
  startTraining: (snapshot: number, options: TrainOptions, by: string) => invoke<TrainingRun[]>("start_training", { snapshot, options, by }),
  cancelTraining: () => invoke<TrainingRun[]>("cancel_training"),
  exportTrainingRun: (run: number, by: string) => invoke<ModelsOverview>("export_training_run", { run, by }),
  storageUsage: () => invoke<Usage>("storage_usage"),
  clearCache: () => invoke<Usage>("clear_cache"),
  exportLetter: (letter: string, path: string) => invoke<void>("export_letter", { letter, path }),
  exportLibraryCsv: (path: string) => invoke<void>("export_library_csv", { path }),
  searchLetters: (query: string) => invoke<string[]>("search_letters", { query }),
  createBackup: (dest: string, by: string) => invoke<BackupSummary>("create_backup", { dest, by }),
  verifyBackup: (dir: string) => invoke<{ created_at: string; created_by: string; files: number }>("verify_backup", { dir }),
  restoreBackup: (dir: string, target: string) => invoke<string>("restore_backup", { dir, target }),
};

// WebView2 on Windows exposes custom protocols as http://<scheme>.localhost.
const BASE = navigator.userAgent.includes("Windows") ? "http://scribe.localhost" : "scribe://localhost";

/** The page as it appears in the letter. `full = false` gives the page before crop and straightening (crop dialog). */
export function pageUrl(p: Pick<PageView, "page_id" | "rotation" | "crop" | "skew" | "tilt_profile">, width: 200 | 400 | 1000 | 1600, full = true) {
  let url = `${BASE}/page/${p.page_id}?w=${width}&rot=${p.rotation}`;
  if (full && p.skew) url += `&skew=${p.skew.toFixed(2)}`;
  if (full && p.tilt_profile?.length) url += `&prof=${p.tilt_profile.map(([y, a]) => `${y.toFixed(3)}:${a.toFixed(2)}`).join(",")}`;
  if (full && p.crop) {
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
