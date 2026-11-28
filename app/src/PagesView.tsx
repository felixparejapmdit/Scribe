import { useEffect, useRef, useState } from "react";
import { api, pageUrl, type Crop, type LetterView, type Library, type PageView } from "./api";
import { CropDialog } from "./CropDialog";

interface Props {
  letter: LetterView;
  prev: LetterView | null;
  next: LetterView | null;
  busy: boolean;
  /** Keyboard shortcuts are suspended while a dialog is open. */
  keysBlocked: boolean;
  run: (action: () => Promise<Library>) => void;
}

/** Segmentation editor for one letter: page order, boundaries, rotation and crop. */
export function PagesView({ letter, prev, next, busy, keysBlocked, run }: Props) {
  const [pageIdx, setPageIdx] = useState(0);
  const [cropPage, setCropPage] = useState<PageView | null>(null);
  const dragFrom = useRef<number | null>(null);
  const pIdx = Math.min(pageIdx, letter.pages.length - 1);
  const page = letter.pages[pIdx];

  useEffect(() => setPageIdx(0), [letter.id]);

  const act = {
    approve: () => run(() => api.approve(letter.id, !letter.approved)),
    mergeNext: () => next && run(() => api.merge([letter.id, next.id])),
    split: (i: number) => i > 0 && run(() => api.split(letter.id, i)),
    rotate: (p: PageView, delta: number) => run(() => api.rotate(letter.id, p.page_id, (p.rotation + delta + 360) % 360)),
    toPrev: (p: PageView) => prev && run(() => api.movePages(letter.id, [p.page_id], prev.id, prev.pages.length)),
    toNext: (p: PageView) => next && run(() => api.movePages(letter.id, [p.page_id], next.id, 0)),
    crop: (p: PageView, c: Crop | null) => run(() => api.crop(letter.id, p.page_id, c)),
    straighten: (pages: string[] | null) => run(() => api.straighten(letter.id, pages)),
    nudge: (p: PageView, delta: number) => run(() => api.setSkew(letter.id, p.page_id, Math.max(-15, Math.min(15, p.skew + delta)))),
    reorder: (from: number, to: number) => {
      if (from === to) return;
      const order = letter.pages.map((p) => p.page_id);
      order.splice(to, 0, ...order.splice(from, 1));
      setPageIdx(to);
      run(() => api.reorder(letter.id, order));
    },
  };

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (keysBlocked || cropPage || busy || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.target instanceof Element && e.target.closest("input, textarea, select")) return;
      const keys: Record<string, () => unknown> = {
        ArrowRight: () => setPageIdx(Math.min(pIdx + 1, letter.pages.length - 1)),
        ArrowLeft: () => setPageIdx(Math.max(pIdx - 1, 0)),
        a: act.approve,
        m: act.mergeNext,
        s: () => act.split(pIdx),
        r: () => act.rotate(page, 90),
        R: () => act.rotate(page, -90),
        "[": () => act.toPrev(page),
        "]": () => act.toNext(page),
        Enter: () => setCropPage(page),
      };
      const handler = keys[e.key];
      if (handler) {
        e.preventDefault();
        handler();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return (
    <>
      <div className="letter-actions">
        <button onClick={() => act.straighten(null)} disabled={busy} title="Measure each page's tilt and straighten it (undo with Ctrl+Z)">
          Straighten pages
        </button>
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
              {p.tilt_profile.length > 0 && <span className="chip">perspective straightened</span>}
              {p.skew !== 0 && (
                <span className="chip">
                  straightened {p.skew > 0 ? "+" : ""}
                  {p.skew.toFixed(1)}°
                </span>
              )}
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
              <button onClick={() => act.straighten([p.page_id])} disabled={busy} title="Measure this page's tilt and straighten it">
                Straighten
              </button>
              <button onClick={() => act.nudge(p, -0.5)} disabled={busy} aria-label="Tilt 0.5 degrees counter-clockwise" title="Fine adjust: 0.5° counter-clockwise">
                ↶0.5°
              </button>
              <button onClick={() => act.nudge(p, 0.5)} disabled={busy} aria-label="Tilt 0.5 degrees clockwise" title="Fine adjust: 0.5° clockwise">
                ↷0.5°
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

      {cropPage && (
        <CropDialog
          page={cropPage}
          onClose={() => setCropPage(null)}
          onSave={(c) => {
            setCropPage(null);
            act.crop(cropPage, c);
          }}
        />
      )}
    </>
  );
}
