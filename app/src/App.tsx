import { useEffect, useMemo, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  errorText,
  pageUrl,
  type Crop,
  type ImportReport,
  type LetterView,
  type Library,
  type PageView,
  type Progress,
  type ScanPreview,
} from "./api";
import { CropDialog } from "./CropDialog";
import { ImportDialog } from "./ImportDialog";

type Filter = "all" | "review" | "approved";

function letterLabel(l: LetterView) {
  const first = l.pages[0];
  const last = l.pages[l.pages.length - 1];
  if (l.pages.some((p) => p.source_name !== first.source_name)) return `${l.pages.length} pages, several files`;
  const range = l.pages.length > 1 ? `pp. ${first.page_number}–${last.page_number}` : `p. ${first.page_number}`;
  return `${first.source_name} · ${range}`;
}

export default function App() {
  const [lib, setLib] = useState<Library | null>(null);
  const [dataRoot, setDataRoot] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [pageIdx, setPageIdx] = useState(0);
  const [filter, setFilter] = useState<Filter>("all");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [scan, setScan] = useState<ScanPreview | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [report, setReport] = useState<ImportReport | null>(null);
  const [cropPage, setCropPage] = useState<PageView | null>(null);
  const lastIndex = useRef(0);
  const dragFrom = useRef<number | null>(null);

  useEffect(() => {
    api.info().then((i) => setDataRoot(i.data_root)).catch((e) => setError(errorText(e)));
    api.library().then(setLib).catch((e) => setError(errorText(e)));
    const unlisten = listen<Progress>("import-progress", (e) => setProgress(e.payload));
    return () => void unlisten.then((f) => f());
  }, []);

  const letters = lib?.letters ?? [];
  const visible = useMemo(
    () => letters.filter((l) => filter === "all" || (filter === "review" ? !l.approved : l.approved)),
    [letters, filter],
  );
  const index = letters.findIndex((l) => l.id === selectedId);
  const letter = index >= 0 ? letters[index] : null;
  const prev = index > 0 ? letters[index - 1] : null;
  const next = index >= 0 && index < letters.length - 1 ? letters[index + 1] : null;
  const pIdx = letter ? Math.min(pageIdx, letter.pages.length - 1) : 0;
  const page = letter?.pages[pIdx] ?? null;
  if (index >= 0) lastIndex.current = index;

  // Keep a selection when the selected letter is retired by a split, merge or move.
  useEffect(() => {
    if (lib && !letter && letters.length) {
      setSelectedId(letters[Math.min(lastIndex.current, letters.length - 1)].id);
    }
  }, [lib, letter, letters]);

  async function run(action: () => Promise<Library>) {
    setBusy(true);
    setError(null);
    try {
      setLib(await action());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function chooseFolder() {
    const folder = await open({ directory: true, multiple: false, title: "Choose a folder of letters" });
    if (typeof folder !== "string") return;
    setBusy(true);
    setError(null);
    try {
      setReport(null);
      setScan(await api.scanFolder(folder));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function startImport() {
    if (!scan) return;
    setProgress({ done: 0, total: scan.new_count, current: "" });
    try {
      setReport(await api.importScanned());
      setLib(await api.library());
    } catch (e) {
      setError(errorText(e));
      setScan(null);
    } finally {
      setProgress(null);
    }
  }

  const select = (l: LetterView) => {
    setSelectedId(l.id);
    setPageIdx(0);
  };
  const step = (delta: number) => {
    const at = visible.findIndex((l) => l.id === selectedId);
    const target = visible[Math.min(visible.length - 1, Math.max(0, at + delta))];
    if (target) select(target);
  };

  const act = {
    approve: () => letter && run(() => api.approve(letter.id, !letter.approved)),
    mergeNext: () => letter && next && run(() => api.merge([letter.id, next.id])),
    split: (i: number) => letter && i > 0 && run(() => api.split(letter.id, i)),
    rotate: (p: PageView, delta: number) => letter && run(() => api.rotate(letter.id, p.page_id, (p.rotation + delta + 360) % 360)),
    toPrev: (p: PageView) => letter && prev && run(() => api.movePages(letter.id, [p.page_id], prev.id, prev.pages.length)),
    toNext: (p: PageView) => letter && next && run(() => api.movePages(letter.id, [p.page_id], next.id, 0)),
    crop: (p: PageView, c: Crop | null) => letter && run(() => api.crop(letter.id, p.page_id, c)),
    undo: () => lib?.undo && run(api.undo),
    reorder: (from: number, to: number) => {
      if (!letter || from === to) return;
      const order = letter.pages.map((p) => p.page_id);
      order.splice(to, 0, ...order.splice(from, 1));
      setPageIdx(to);
      return run(() => api.reorder(letter.id, order));
    },
  };

  // Re-bound every render so handlers always see current state.
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (scan || cropPage || busy) return;
      if (e.target instanceof Element && e.target.closest("input, textarea, select")) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        act.undo();
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const handled = (() => {
        switch (e.key) {
          case "ArrowDown":
          case "j":
            return step(1), true;
          case "ArrowUp":
          case "k":
            return step(-1), true;
          case "ArrowRight":
            return letter && setPageIdx(Math.min(pIdx + 1, letter.pages.length - 1)), true;
          case "ArrowLeft":
            return setPageIdx(Math.max(pIdx - 1, 0)), true;
          case "a":
            return act.approve(), true;
          case "m":
            return act.mergeNext(), true;
          case "s":
            return act.split(pIdx), true;
          case "r":
            return page && act.rotate(page, 90), true;
          case "R":
            return page && act.rotate(page, -90), true;
          case "[":
            return page && act.toPrev(page), true;
          case "]":
            return page && act.toNext(page), true;
          case "Enter":
            return page && setCropPage(page), true;
          default:
            return false;
        }
      })();
      if (handled) e.preventDefault();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const counts = {
    all: letters.length,
    review: letters.filter((l) => !l.approved).length,
    approved: letters.filter((l) => l.approved).length,
  };

  return (
    <div className="app" aria-busy={busy}>
      <header className="topbar">
        <div className="brand">
          <span className="logo" aria-hidden>
            S
          </span>
          Scribe
        </div>
        <span className="muted data-root" title="Private data folder">
          {dataRoot}
        </span>
        <span className="spacer" />
        <span className="local-badge" title="Import and segmentation run entirely on this computer">
          Local only
        </span>
        <button onClick={act.undo} disabled={!lib?.undo || busy} title="Undo (Ctrl+Z)">
          Undo{lib?.undo ? ` ${lib.undo.replace("_", " ")}` : ""}
        </button>
        <button className="primary" onClick={chooseFolder} disabled={busy}>
          Import folder…
        </button>
      </header>

      {error && (
        <div className="error" role="alert">
          <span>{error}</span>
          <button onClick={() => setError(null)} aria-label="Dismiss error">
            ✕
          </button>
        </div>
      )}

      <div className="body">
        <nav className="sidebar" aria-label="Letters">
          <div className="filters" role="tablist">
            {(["all", "review", "approved"] as const).map((f) => (
              <button key={f} role="tab" aria-selected={filter === f} className={filter === f ? "active" : ""} onClick={() => setFilter(f)}>
                {f === "all" ? "All" : f === "review" ? "To review" : "Approved"} <span className="count">{counts[f]}</span>
              </button>
            ))}
          </div>
          <ol className="letter-list">
            {visible.map((l) => (
              <li key={l.id}>
                <button className={l.id === selectedId ? "letter-item selected" : "letter-item"} aria-current={l.id === selectedId} onClick={() => select(l)}>
                  <span className="letter-title">Letter {letters.indexOf(l) + 1}</span>
                  <span className="letter-sub">{letterLabel(l)}</span>
                  <span className="badges">
                    {l.approved ? (
                      <span className="badge ok">Approved</span>
                    ) : l.needs_attention ? (
                      <span className="badge warn">Check boundaries</span>
                    ) : (
                      <span className="badge">Unreviewed</span>
                    )}
                    <span className="badge plain">{l.pages.length} p.</span>
                  </span>
                </button>
              </li>
            ))}
          </ol>
        </nav>

        <main className="editor">
          {!lib ? (
            <p className="empty muted">Loading library…</p>
          ) : letters.length === 0 ? (
            <div className="empty">
              <h1>No letters yet</h1>
              <p className="muted">Import a folder of PDFs or page scans. Scribe proposes where each letter begins and ends; you review and correct every proposal.</p>
              <button className="primary" onClick={chooseFolder}>
                Import folder…
              </button>
            </div>
          ) : letter ? (
            <>
              <div className="letter-head">
                <div>
                  <h1>
                    Letter {index + 1} <span className="muted">of {letters.length}</span>
                  </h1>
                  <p className="muted mono" title="Stable letter ID">
                    {letter.id} · version {letter.version}
                    {letter.split_from && <> · split from {letter.split_from}</>}
                  </p>
                </div>
                <span className="spacer" />
                {next && (
                  <button onClick={act.mergeNext} disabled={busy} title="Merge with the next letter (M)">
                    Merge with next
                  </button>
                )}
                <button className={letter.approved ? "" : "primary approve"} onClick={act.approve} disabled={busy} title="Approve boundaries (A)">
                  {letter.approved ? "Revoke approval" : "Approve boundaries"}
                </button>
              </div>

              <details className="reasons" open={letter.needs_attention} key={letter.id}>
                <summary>
                  {letter.confidence === null
                    ? "Grouping set by an edit"
                    : `Automatic grouping · confidence ${Math.round(letter.confidence * 100)}%`}
                  {letter.needs_attention && <span className="badge warn">Check boundaries</span>}
                </summary>
                <ul>
                  {letter.reasons.map((r, i) => (
                    <li key={i}>{r}</li>
                  ))}
                </ul>
                <p className="muted small">Proposals use page images only (blank pages, paper, ink, page size). They are signals, not proof.</p>
              </details>

              <ol className="pages">
                {letter.pages.map((p, i) => (
                  <li
                    key={p.page_id}
                    className={i === pIdx ? "page selected" : "page"}
                    draggable
                    onDragStart={() => (dragFrom.current = i)}
                    onDragOver={(e) => e.preventDefault()}
                    onDrop={() => dragFrom.current !== null && act.reorder(dragFrom.current, i)}
                    onClick={() => setPageIdx(i)}
                    onDoubleClick={() => setCropPage(p)}
                  >
                    {i > 0 && (
                      <button className="split-here" onClick={() => act.split(i)} disabled={busy} title="Start a new letter at this page (S)">
                        ✂ Split here
                      </button>
                    )}
                    <div className="thumb">
                      <img src={pageUrl(p, 400)} alt={`${p.source_name} page ${p.page_number}`} loading="lazy" draggable={false} />
                    </div>
                    <div className="page-meta">
                      <span>
                        {i + 1}. {p.source_name} p. {p.page_number}
                      </span>
                      {p.blank && <span className="chip">blank</span>}
                      {p.rotation !== 0 && <span className="chip">{p.rotation}°</span>}
                      {p.crop && <span className="chip">cropped</span>}
                    </div>
                    <div className="page-actions">
                      <button onClick={() => act.rotate(p, -90)} disabled={busy} aria-label="Rotate left" title="Rotate left (Shift+R)">
                        ⟲
                      </button>
                      <button onClick={() => act.rotate(p, 90)} disabled={busy} aria-label="Rotate right" title="Rotate right (R)">
                        ⟳
                      </button>
                      <button onClick={() => setCropPage(p)} title="View and crop (Enter)">
                        View / crop
                      </button>
                      {i === 0 && prev && (
                        <button onClick={() => act.toPrev(p)} disabled={busy} title="Move to the end of the previous letter ([)">
                          ← To previous
                        </button>
                      )}
                      {i === letter.pages.length - 1 && next && (
                        <button onClick={() => act.toNext(p)} disabled={busy} title="Move to the start of the next letter (])">
                          To next →
                        </button>
                      )}
                    </div>
                  </li>
                ))}
              </ol>
            </>
          ) : null}
        </main>
      </div>

      <footer className="hints" aria-label="Keyboard shortcuts">
        <kbd>↑</kbd>
        <kbd>↓</kbd> letter · <kbd>←</kbd>
        <kbd>→</kbd> page · <kbd>S</kbd> split · <kbd>M</kbd> merge next · <kbd>[</kbd> <kbd>]</kbd> move page · <kbd>R</kbd> rotate ·{" "}
        <kbd>Enter</kbd> view/crop · <kbd>A</kbd> approve · <kbd>Ctrl</kbd>+<kbd>Z</kbd> undo · drag pages to reorder
      </footer>

      {scan && (
        <ImportDialog
          scan={scan}
          progress={progress}
          report={report}
          onImport={startImport}
          onCancelImport={() => void api.cancelImport()}
          onClose={() => {
            setScan(null);
            setReport(null);
          }}
        />
      )}
      {cropPage && letter && (
        <CropDialog
          page={cropPage}
          onClose={() => setCropPage(null)}
          onSave={(c) => {
            setCropPage(null);
            act.crop(cropPage, c);
          }}
        />
      )}
    </div>
  );
}
