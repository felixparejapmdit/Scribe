import { Fragment, useEffect, useMemo, useState, type ReactNode } from "react";
import { LetterMetaPanel } from "./LetterMetaPanel";
import { LinesOverlay } from "./LinesOverlay";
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
  teacher: "Cloud teacher",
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
  /** Offline transcription with the active model, when one exists. */
  onLocal?: () => void;
  /** Changes when transcripts were added elsewhere (e.g. a Gemini batch). */
  reloadToken: number;
}

/** Side-by-side review: original handwriting on the left, editable transcript on the right. */
export function TranscriptView({ letter, user, teacherEnabled, onOpenTeacher, onLocal, onChanged, reloadToken }: Props) {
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
  const [focusedLine, setFocusedLine] = useState<number | null>(null);
  /** Typing a transcript from scratch (no machine draft). */
  const [manual, setManual] = useState(false);
  /** Held-out test letter: typed blind it stays in the test set; an AI draft first takes it out (Gemini stays available). */
  const heldOut = letter.split === "test";

  const load = (select?: "newest") =>
    api
      .letterTranscripts(letter.id)
      .then((d) => {
        setData(d);
        const current = d.history.filter((r) => letter.text_versions.includes(r.letter_version));
        if (select === "newest" || !current.some((r) => r.id === selId)) setSelId(current.at(-1)?.id ?? null);
      })
      .catch((e) => setError(errorText(e)));

  useEffect(() => {
    setSelId(null);
    setManual(false);
    setCompareId(null);
    setPageIdx(0);
    setData(null);
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [letter.id, letter.version]);

  useEffect(() => {
    if (reloadToken) load("newest");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reloadToken]);

  const selected = data?.history.find((r) => r.id === selId) ?? null;
  const compare = data?.history.find((r) => r.id === compareId) ?? null;
  useEffect(() => {
    if (manual) setDraft({ pages: letter.pages.map((p) => ({ page_id: p.page_id, lines: [{ text: "" }] })) });
    else setDraft(selected ? structuredClone(selected.transcript) : null);
    setNote("");
  }, [selected?.id, manual]);

  const changed = useMemo(() => !!(selected && draft && !sameText(selected.transcript, draft)), [selected, draft]);
  const outdated = !manual && selected && !letter.text_versions.includes(selected.letter_version);
  const page = letter.pages[Math.min(pageIdx, letter.pages.length - 1)];
  const draftPage = draft?.pages.find((p) => p.page_id === page.page_id);
  const comparePage = compare?.transcript.pages.find((p) => p.page_id === page.page_id);

  const editLines = (fn: (lines: Line[]) => Line[]) =>
    setDraft((d) => d && { pages: d.pages.map((p) => (p.page_id === page.page_id ? { ...p, lines: fn([...p.lines]) } : p)) });

  async function review(status: ReviewStatus | "manual") {
    if (!draft || (!selected && status !== "manual")) return;
    setBusy(true);
    setError(null);
    try {
      localStorageSet("scribe.reviewer", reviewer);
      setData(
        status === "manual"
          ? await api.manualTranscript(letter.id, draft, reviewer)
          : await api.reviewTranscript(letter.id, selected!.id, draft, status, reviewer, note || null),
      );
      setManual(false);
      await load("newest");
      onChanged();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const failedRuns = data?.runs?.filter((r) => r.status === "failed") ?? [];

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
        <LinesOverlay
          letterId={letter.id}
          letterVersion={letter.version}
          pageId={page.page_id}
          lineCount={draftPage?.lines.length ?? 0}
          focusedLine={focusedLine}
          reviewer={reviewer}
          imageSrc={pageUrl(page, 1600)}
          imageAlt={`${page.source_name} page ${page.page_number}`}
          zoom={zoom}
          onStraighten={async () => {
            await api.straighten(letter.id, [page.page_id]);
            onChanged();
          }}
        />
      </section>

      <section className="text-panel" aria-label="Transcript">
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
        {!data ? (
          <p className="muted">Loading…</p>
        ) : !manual && (data.history.length === 0 || !selected) ? (
          <div className="empty-transcript">
            <h3>No transcript for this version yet</h3>
            <p className="muted">
              {teacherEnabled
                ? "Gemini transcribes it in the cloud, only after your authorization. "
                : __GEMINI__
                  ? "Turn on Gemini transcription in Settings to transcribe it in the cloud. "
                  : ""}
              A reviewer can also type it from the handwriting.
            </p>
            {heldOut && (
              <p className="inline-warn">
                Held-out test letter: type it manually first to keep it in the blind test set. A Gemini or local draft made before that takes it out of the
                test set.
              </p>
            )}
            {teacherEnabled && letter.approved && (
              <button className="primary" onClick={onOpenTeacher}>
                Transcribe with Gemini…
              </button>
            )}
            {teacherEnabled && !letter.approved && <p className="muted small">Approve this letter's boundaries before sending it to Gemini.</p>}
            {onLocal && (
              <button className={teacherEnabled ? "" : "primary"} onClick={onLocal}>
                Transcribe locally
              </button>
            )}
            <button onClick={() => setManual(true)}>Type it manually</button>
            <p className="muted small">A manual transcript is typed from the handwriting without any machine draft, which also suits blind test references.</p>
          </div>
        ) : (
          <>
            {manual ? (
              <p className="inline-warn">Typing a new transcript from the handwriting. Press Enter for a new line.</p>
            ) : (
            <div className="revision-bar">
              <label>
                Revision{" "}
                <select value={selId ?? ""} onChange={(e) => setSelId(Number(e.target.value))}>
                  {data.history.map((r) => (
                    <option key={r.id} value={r.id}>
                      {describe(r)}
                      {letter.text_versions.includes(r.letter_version) ? "" : " · outdated pages"}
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
              {teacherEnabled && letter.approved && (
                <button onClick={onOpenTeacher} title="Send this letter to Gemini, after your authorization">
                  Transcribe with Gemini…
                </button>
              )}
            </div>
            )}
            {selected?.note && !manual && <p className="muted small">Note: {selected.note}</p>}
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
                        onFocus={() => setFocusedLine(i)}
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
                  {manual ? (
                    <>
                      <button onClick={() => setManual(false)} disabled={busy}>
                        Cancel
                      </button>
                      <button className="primary" onClick={() => review("manual")} disabled={busy}>
                        Save transcript
                      </button>
                    </>
                  ) : (
                    <>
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
                    </>
                  )}
                </div>
                <p className="muted small">Every review is saved as a new revision. The original machine draft is never overwritten.</p>
              </div>
            )}
          </>
        )}
        {__STUDIO__ && <LetterMetaPanel letterId={letter.id} reviewer={reviewer} />}
        {failedRuns.length > 0 && (
          <details className="runs">
            <summary>{failedRuns.length} failed cloud teacher run(s)</summary>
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
export function localStorageGet(key: string) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
export function localStorageSet(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* not persisted */
  }
}
