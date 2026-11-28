import { useEffect, useRef, useState, type PointerEvent } from "react";
import { pageUrl, type Crop, type PageView } from "./api";

const MIN_SIDE = 0.05; // matches scribe-core Crop::validate
const clamp = (v: number) => Math.min(1, Math.max(0, v));
const round = (v: number) => Math.round(v * 10000) / 10000;

interface Props {
  page: PageView;
  onSave: (crop: Crop | null) => void;
  onClose: () => void;
}

/** Large page view with a drag-to-crop overlay. Crops are stored as metadata; originals never change. */
export function CropDialog({ page, onSave, onClose }: Props) {
  const [rect, setRect] = useState<Crop | null>(page.crop);
  const [loaded, setLoaded] = useState(false);
  const start = useRef<{ x: number; y: number } | null>(null);
  const img = useRef<HTMLImageElement>(null);

  const valid = rect !== null && rect.x1 - rect.x0 >= MIN_SIDE && rect.y1 - rect.y0 >= MIN_SIDE;
  const canSave = valid || (rect === null && page.crop !== null);
  const save = () => canSave && onSave(rect && { x0: round(rect.x0), y0: round(rect.y0), x1: round(rect.x1), y1: round(rect.y1) });

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      if (e.key === "Enter") save();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const point = (e: PointerEvent) => {
    const r = img.current!.getBoundingClientRect();
    return { x: clamp((e.clientX - r.left) / r.width), y: clamp((e.clientY - r.top) / r.height) };
  };
  const down = (e: PointerEvent<HTMLDivElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    const p = point(e);
    start.current = p;
    setRect({ x0: p.x, y0: p.y, x1: p.x, y1: p.y });
  };
  const move = (e: PointerEvent) => {
    if (!start.current) return;
    const s = start.current;
    const p = point(e);
    setRect({ x0: Math.min(s.x, p.x), y0: Math.min(s.y, p.y), x1: Math.max(s.x, p.x), y1: Math.max(s.y, p.y) });
  };

  return (
    <div className="backdrop" role="dialog" aria-modal="true" aria-labelledby="crop-title">
      <div className="modal crop-modal">
        <header>
          <h2 id="crop-title">
            {page.source_name} · page {page.page_number}
          </h2>
          <p className="muted">Drag across the page to set a crop (shown before straightening). The original file is never changed.</p>
        </header>
        <div className="crop-stage">
          {!loaded && <p className="muted">Rendering page…</p>}
          <div className="crop-frame" onPointerDown={down} onPointerMove={move} onPointerUp={() => (start.current = null)}>
            <img
              ref={img}
              src={pageUrl(page, 1600, false)}
              alt={`${page.source_name} page ${page.page_number}`}
              draggable={false}
              onLoad={() => setLoaded(true)}
            />
            {rect && (
              <div
                className={`crop-rect ${valid ? "" : "too-small"}`}
                style={{
                  left: `${rect.x0 * 100}%`,
                  top: `${rect.y0 * 100}%`,
                  width: `${(rect.x1 - rect.x0) * 100}%`,
                  height: `${(rect.y1 - rect.y0) * 100}%`,
                }}
              />
            )}
          </div>
        </div>
        <footer>
          <button onClick={() => setRect(null)} disabled={rect === null}>
            Clear crop
          </button>
          <span className="spacer" />
          <button onClick={onClose}>Cancel</button>
          <button className="primary" onClick={save} disabled={!canSave}>
            Save
          </button>
        </footer>
      </div>
    </div>
  );
}
