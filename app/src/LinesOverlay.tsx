import { useEffect, useRef, useState, type PointerEvent } from "react";
import { api, errorText, type Band, type Layout } from "./api";

interface Props {
  letterId: string;
  letterVersion: number;
  pageId: string;
  /** Lines in the transcript for this page; a dataset needs the same number of bands. */
  lineCount: number;
  focusedLine: number | null;
  reviewer: string;
  imageSrc: string;
  imageAlt: string;
  zoom: number;
  /** Measures and corrects this page's tilt (a new letter version; lines are then re-detected). */
  onStraighten: () => Promise<void>;
}

const MIN = 0.004;

/** Line bands over the page image. Detection only proposes; the reviewer adjusts and saves. */
export function LinesOverlay({ letterId, letterVersion, pageId, lineCount, focusedLine, reviewer, imageSrc, imageAlt, zoom, onStraighten }: Props) {
  const [layout, setLayout] = useState<Layout | null>(null);
  const [bands, setBands] = useState<Band[]>([]);
  const [sel, setSel] = useState<number | null>(null);
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [show, setShow] = useState(true);
  const host = useRef<HTMLDivElement>(null);
  const drag = useRef<{ i: number; edge: 0 | 1 } | null>(null);

  useEffect(() => {
    setLayout(null);
    setSel(null);
    setDirty(false);
    api
      .lineLayout(letterId, pageId)
      .then((l) => {
        setLayout(l);
        setBands(l.bands);
      })
      .catch((e) => setError(errorText(e)));
  }, [letterId, letterVersion, pageId]);

  const update = (next: Band[]) => {
    setBands(next);
    setDirty(true);
  };
  const y = (e: PointerEvent) => {
    const r = host.current!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientY - r.top) / r.height));
  };
  const onMove = (e: PointerEvent) => {
    if (!drag.current) return;
    const { i, edge } = drag.current;
    const v = y(e);
    const next = bands.map((b) => [...b] as Band);
    if (edge === 0) next[i][0] = Math.min(Math.max(v, i > 0 ? next[i - 1][1] : 0), next[i][1] - MIN);
    else next[i][1] = Math.max(Math.min(v, i + 1 < next.length ? next[i + 1][0] : 1), next[i][0] + MIN);
    update(next);
  };

  async function save() {
    setError(null);
    try {
      const l = await api.saveLineLayout(letterId, pageId, bands, reviewer);
      setLayout(l);
      setDirty(false);
    } catch (e) {
      setError(errorText(e));
    }
  }

  const act = {
    detect: async () => {
      try {
        update(await api.detectLines(letterId, pageId));
        setSel(null);
      } catch (e) {
        setError(errorText(e));
      }
    },
    split: () => {
      if (sel === null) return;
      const [a, b] = bands[sel];
      const mid = (a + b) / 2;
      update([...bands.slice(0, sel), [a, mid], [mid, b], ...bands.slice(sel + 1)]);
    },
    merge: () => {
      if (sel === null || sel + 1 >= bands.length) return;
      update([...bands.slice(0, sel), [bands[sel][0], bands[sel + 1][1]], ...bands.slice(sel + 2)]);
    },
    remove: () => {
      if (sel === null) return;
      update(bands.filter((_, i) => i !== sel));
      setSel(null);
    },
    add: () => {
      const after = sel ?? bands.length - 1;
      const top = after >= 0 ? bands[after][1] : 0;
      const bottom = after + 1 < bands.length ? bands[after + 1][0] : 1;
      if (bottom - top < MIN * 2) return setError("No free space below the selected line; adjust bands first.");
      const h = Math.min(0.03, bottom - top);
      update([...bands.slice(0, after + 1), [top, top + h], ...bands.slice(after + 1)]);
      setSel(after + 1);
    },
  };

  const mismatch = layout && bands.length !== lineCount;
  // A band much taller than the rest usually holds two or more handwritten lines, which a line model cannot read.
  const heights = bands.map((b) => b[1] - b[0]).sort((a, b) => a - b);
  const median = heights[Math.floor(heights.length / 2)] ?? 0;
  const tall = bands.length >= 3 ? bands.flatMap((b, i) => (b[1] - b[0] > median * 1.8 ? [i] : [])) : [];
  return (
    <>
      <div className="lines-toolbar">
        <label className="check-inline">
          <input type="checkbox" checked={show} onChange={(e) => setShow(e.target.checked)} /> Lines
        </label>
        <span className={mismatch ? "count-warn" : "muted"}>
          {bands.length} marked · {lineCount} in transcript
        </span>
        <span className={layout?.source === "human" && !dirty ? "badge ok" : "badge"}>
          {dirty ? "unsaved" : layout?.source === "human" ? `saved by ${layout.created_by}` : "detected, not saved"}
        </span>
        <span className="spacer" />
        <button onClick={() => onStraighten().catch((e) => setError(errorText(e)))} title="Straighten a tilted page; lines are then detected on the straight page">
          Straighten
        </button>
        <button onClick={act.detect} title="Detect lines again">Detect</button>
        <button onClick={act.add}>Add</button>
        <button onClick={act.split} disabled={sel === null}>Split</button>
        <button onClick={act.merge} disabled={sel === null || sel + 1 >= bands.length}>Merge ↓</button>
        <button onClick={act.remove} disabled={sel === null}>Delete</button>
        <button className="primary" onClick={save} disabled={!layout || (!dirty && layout.source === "human")}>
          Save lines
        </button>
      </div>
      {error && <div className="lines-error">{error}</div>}
      {tall.length > 0 && (
        <div className="lines-error" role="status">
          {tall.length === 1 ? "Line" : "Lines"} {tall.map((i) => i + 1).join(", ")} {tall.length === 1 ? "looks" : "look"} much taller than the
          others and may hold several handwritten lines: select it and Split, or drag its edges, then Save lines.
        </div>
      )}
      <div className="image-scroll">
        <div className="image-stack" style={{ width: `${zoom * 100}%` }}>
          <img src={imageSrc} alt={imageAlt} draggable={false} />
      {show && (
        <div ref={host} className="bands" onPointerMove={onMove} onPointerUp={() => (drag.current = null)} onPointerLeave={() => (drag.current = null)}>
          {bands.map((b, i) => (
            <div
              key={i}
              className={`band${i === sel ? " sel" : ""}${i === focusedLine ? " focus" : ""}${i >= lineCount ? " extra" : ""}${tall.includes(i) ? " tall" : ""}`}
              style={{ top: `${b[0] * 100}%`, height: `${(b[1] - b[0]) * 100}%` }}
              onPointerDown={(e) => {
                e.stopPropagation();
                setSel(i);
              }}
            >
              <span className="band-no">{i + 1}</span>
              {i === sel &&
                ([0, 1] as const).map((edge) => (
                  <div
                    key={edge}
                    className={edge === 0 ? "edge top" : "edge bottom"}
                    onPointerDown={(e) => {
                      e.stopPropagation();
                      (e.currentTarget.parentElement!.parentElement as HTMLElement).setPointerCapture(e.pointerId);
                      drag.current = { i, edge };
                    }}
                  />
                ))}
            </div>
          ))}
        </div>
      )}
        </div>
      </div>
    </>
  );
}
