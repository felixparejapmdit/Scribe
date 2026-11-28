import { Fragment, useEffect, useMemo, useState, type ReactNode } from "react";
import {
  api,
  errorText,
  pageUrl,
  type LetterTranscripts,
  type LetterView,
  type Line,
  type ReviewStatus,
  type Transcript,
  type TranscriptRecord,
} from "./api";

const ILLEGIBLE = "[illegible]";

const ORIGIN: Record<TranscriptRecord["origin"], string> = {
  teacher: "Gemini (cloud)",
  student: "Local model",
  human: "Human",
};

function sameText(a: Transcript, b: Transcript) {
  return (
    a.pages.length === b.pages.length &&
    a.pages.every((p, i) => p.lines.length === b.pages[i].lines.length && p.lines.every((l, j) => l.text === b.pages[i].lines[j].text))
  );
}

/** Renders a line with [illegible] and uncertain words highlighted. */
export function Highlighted({ line }: { line: Line }) {
  const words = new Set(line.uncertain ?? []);
  const parts: ReactNode[] = [];
  line.text.split(/(\[illegible\]|\s+)/).forEach((tok, i) => {
    if (tok === ILLEGIBLE) parts.push(<mark key={i} className="illegible">{tok}</mark>);
    else if (words.has(tok)) parts.push(<mark key={i} className="uncertain" title="Uncertain reading">{tok}</mark>);
    else parts.push(<Fragment key={i}>{tok}</Fragment>);
  });
  return <>{parts}</>;
}

function describe(r: TranscriptRecord) {
  const who = r.origin === "human" ? r.reviewer : r.model_id;
  return `#${r.id} · ${ORIGIN[r.origin]}${who ? ` (${who})` : ""} · ${r.review_status} · ${r.created_at.slice(0, 16).replace("T", " ")}`;
}

interface Props {
  letter: LetterView;
  user: string;
  teacherEnabled: boolean;
  onOpenTeacher: () => void;
  onChanged: () => void;
  /** Extra controls for the page image panel (line layout, added in M4). */
  renderPageTools?: (pageIndex: number, lineCount: number) => ReactNode;
  emptyActions?: ReactNode;
}

/** Side-by-side review: original handwriting on the left, editable transcript on the right. */
export function TranscriptView({ letter, user, teacherEnabled, onOpenTeacher, onChanged, renderPageTools, emptyActions }: Props) {
  const [data, setData] = useState<LetterTranscripts | null>(null);
  const [selId, setSelId] = useState<number | null>(null);
  const [compareId, setCompareId] = useState<number | null>(null);
  const [draft, setDraft] = useState<Transcript | null>(null);
  const [pageIdx, setPageIdx] = useState(0);
  const [zoom, setZoom] = useState(1);
  const [reviewer, setReviewer] = useState(() => localStorageGet("scribe.reviewer") ?? user);
  const [note, setNote] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = (select?: "newest") =>
    api
      .letterTranscripts(letter.id)
      .then((d) => {
        setData(d);
        const current = d.history.filter((r) => r.letter_version === letter.version);
        if (select === "newest" || !current.some((r) => r.id === selId)) setSelId(current.at(-1)?.id ?? null);
      })
      .catch((e) => setError(errorText(e)));

  useEffect(() => {
    setSelId(null);
    setCompareId(null);
    setPageIdx(0);
    setData(null);
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [letter.id, letter.version]);

  const selected = data?.history.find((r) => r.id === selId) ?? null;
  const compare = data?.history.find((r) => r.id === compareId) ?? null;
  useEffect(() => {
    setDraft(selected ? structuredClone(selected.transcript) : null);
    setNote("");
  }, [selected?.id]);

  const changed = useMemo(() => !!(selected && draft && !sameText(selected.transcript, draft)), [selected, draft]);
  const outdated = selected && selected.letter_version !== letter.version;
  const page = letter.pages[Math.min(pageIdx, letter.pages.length - 1)];
  const draftPage = draft?.pages.find((p) => p.page_id === page.page_id);
  const comparePage = compare?.transcript.pages.find((p) => p.page_id === page.page_id);

  const editLines = (fn: (lines: Line[]) => Line[]) =>
    setDraft((d) => d && { pages: d.pages.map((p) => (p.page_id === page.page_id ? { ...p, lines: fn([...p.lines]) } : p)) });

  async function review(status: ReviewStatus) {
    if (!selected || !draft) return;
    setBusy(true);
    setError(null);
    try {
      localStorageSet("scribe.reviewer", reviewer);
      setData(await api.reviewTranscript(letter.id, selected.id, draft, status, reviewer, note || null));
      await load("newest");
      onChanged();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const failedRuns = data?.runs.filter((r) => r.status === "failed") ?? [];

  return (
    <div className="transcript-view">
      <section className="image-panel" aria-label="Original handwriting">
        <div className="panel-bar">
          {letter.pages.map((p, i) => (
            <button key={p.page_id} className={i === pageIdx ? "active" : ""} onClick={() => setPageIdx(i)} aria-pressed={i === pageIdx}>
              p.{i + 1}
            </button>
          ))}
          <span className="spacer" />
          <button onClick={() => setZoom((z) => Math.max(1, z - 0.5))} aria-label="Zoom out" disabled={zoom <= 1}>
            −
          </button>
          <span className="muted small">{Math.round(zoom * 100)}%</span>
          <button onClick={() => setZoom((z) => Math.min(3, z + 0.5))} aria-label="Zoom in" disabled={zoom >= 3}>
            +
          </button>
        </div>
        <div className="image-scroll">
          <div className="image-stack" style={{ width: `${zoom * 100}%` }}>
            <img src={pageUrl(page, 1600)} alt={`${page.source_name} page ${page.page_number}`} />
            {renderPageTools?.(pageIdx, draftPage?.lines.length ?? 0)}
          </div>
        </div>
      </section>

      <section className="text-panel" aria-label="Transcript">
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        {!data ? (
          <p className="muted">Loading…</p>
        ) : data.history.length === 0 || !selected ? (
          <div className="empty-transcript">
            <h3>No transcript for this version yet</h3>
            <p className="muted">
              Reference transcriptions come from Gemini (cloud, only with authorization) or from a reviewer typing one. Local transcription arrives
              with the embedded model.
            </p>
            {teacherEnabled && letter.approved && (
              <button className="primary" onClick={onOpenTeacher}>
                Transcribe with Gemini…
              </button>
            )}
            {teacherEnabled && !letter.approved && <p className="muted small">Approve this letter's boundaries before sending it to Gemini.</p>}
            {emptyActions}
          </div>
        ) : (
          <>
            <div className="revision-bar">
              <label>
                Revision{" "}
                <select value={selId ?? ""} onChange={(e) => setSelId(Number(e.target.value))}>
                  {data.history.map((r) => (
                    <option key={r.id} value={r.id}>
                      {describe(r)}
                      {r.letter_version !== letter.version ? " · outdated pages" : ""}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                Compare with{" "}
                <select value={compareId ?? ""} onChange={(e) => setCompareId(e.target.value ? Number(e.target.value) : null)}>
                  <option value="">—</option>
                  {data.history
                    .filter((r) => r.id !== selId)
                    .map((r) => (
                      <option key={r.id} value={r.id}>
                        {describe(r)}
                      </option>
                    ))}
                </select>
              </label>
            </div>
            {selected.note && <p className="muted small">Note: {selected.note}</p>}
            {outdated && <p className="inline-warn">The pages changed after this revision was made; it can be read but not reviewed.</p>}

            <ol className="tlines">
              {draftPage?.lines.map((l, i) => {
                const other = comparePage?.lines[i];
                const flagged = l.text.includes(ILLEGIBLE) || (l.uncertain?.length ?? 0) > 0;
                return (
                  <li key={i} className={flagged ? "flagged" : ""}>
                    <span className="ln">{i + 1}</span>
                    <div className="tline-body">
                      <input
                        value={l.text}
                        aria-label={`Page ${pageIdx + 1}, line ${i + 1}`}
                        disabled={!!outdated}
                        onChange={(e) => editLines((ls) => ((ls[i] = { ...ls[i], text: e.target.value }), ls))}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            editLines((ls) => (ls.splice(i + 1, 0, { text: "" }), ls));
                            requestAnimationFrame(() => (document.querySelectorAll<HTMLInputElement>(".tlines input")[i + 1] ?? null)?.focus());
                          }
                          if (e.key === "Backspace" && l.text === "" && draftPage.lines.length > 1) {
                            e.preventDefault();
                            editLines((ls) => (ls.splice(i, 1), ls));
                          }
                        }}
                      />
                      {flagged && (
                        <div className="highlight">
                          <Highlighted line={l} />
                          {(l.uncertain ?? []).map((w) => (
                            <button
                              key={w}
                              className="chip-btn"
                              title="Reading confirmed: remove the uncertainty mark"
                              disabled={!!outdated}
                              onClick={() => editLines((ls) => ((ls[i] = { ...ls[i], uncertain: (ls[i].uncertain ?? []).filter((x) => x !== w) }), ls))}
                            >
                              {w} ✓
                            </button>
                          ))}
                        </div>
                      )}
                      {compare && (
                        <div className={other?.text === l.text ? "cmp" : "cmp diff"}>
                          {ORIGIN[compare.origin]}: {other ? <Highlighted line={other} /> : <em>no line</em>}
                        </div>
                      )}
                    </div>
                  </li>
                );
              })}
              {draftPage && draftPage.lines.length === 0 && <li className="muted">No lines on this page.</li>}
            </ol>
            {!outdated && (
              <button className="small-btn" onClick={() => editLines((ls) => [...ls, { text: "" }])}>
                + Add line
              </button>
            )}

            {!outdated && (
              <div className="review-bar">
                <label>
                  Reviewer <input value={reviewer} onChange={(e) => setReviewer(e.target.value)} />
                </label>
                <label className="grow">
                  Note <input value={note} onChange={(e) => setNote(e.target.value)} placeholder="optional" />
                </label>
                <div className="review-actions">
                  <button onClick={() => review("rejected")} disabled={busy}>
                    Reject
                  </button>
                  <button onClick={() => review("ambiguous")} disabled={busy}>
                    Ambiguous
                  </button>
                  {changed ? (
                    <button className="primary" onClick={() => review("corrected")} disabled={busy}>
                      Save as corrected
                    </button>
                  ) : (
                    <button className="primary approve" onClick={() => review("verified")} disabled={busy}>
                      Mark verified
                    </button>
                  )}
                </div>
                <p className="muted small">Every review is saved as a new revision. Gemini's original output is never overwritten.</p>
              </div>
            )}
          </>
        )}
        {failedRuns.length > 0 && (
          <details className="runs">
            <summary>{failedRuns.length} failed Gemini request(s)</summary>
            <ul>
              {failedRuns.map((r) => (
                <li key={r.id}>
                  #{r.id} {r.model}: {r.error} ({r.attempts} attempt(s), {r.finished_at.slice(0, 16).replace("T", " ")})
                </li>
              ))}
            </ul>
          </details>
        )}
      </section>
    </div>
  );
}

// localStorage can throw (private mode, blocked storage): treat as a convenience only.
function localStorageGet(key: string) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function localStorageSet(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* not persisted */
  }
}
