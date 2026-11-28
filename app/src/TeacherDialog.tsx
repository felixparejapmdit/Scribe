import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, type Estimate, type Progress, type RunReport } from "./api";

interface Props {
  letters: string[];
  user: string;
  onClose: (changed: boolean) => void;
}

/** Shows exactly what would leave the computer and requires explicit confirmation before sending. */
export function TeacherDialog({ letters, user, onClose }: Props) {
  const [est, setEst] = useState<Estimate | null>(null);
  const [purpose, setPurpose] = useState("Reference transcription for the Scribe training and evaluation dataset");
  const [grantedBy, setGrantedBy] = useState(user);
  const [confirmed, setConfirmed] = useState(false);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [report, setReport] = useState<RunReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.teacherEstimate(letters, false).then(setEst).catch((e) => setError(errorText(e)));
    const un = listen<Progress>("teacher-progress", (e) => setProgress(e.payload));
    return () => void un.then((f) => f());
  }, [letters]);

  async function send() {
    if (!est) return;
    setError(null);
    setProgress({ done: 0, total: est.eligible.length, current: "" });
    try {
      setReport(await api.teacherRun(est.eligible, purpose, grantedBy, false));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setProgress(null);
    }
  }

  const canSend = !!est && est.eligible.length > 0 && confirmed && purpose.trim() && grantedBy.trim();

  return (
    <div className="backdrop" role="dialog" aria-modal="true" aria-labelledby="teacher-title">
      <div className="modal teacher-modal">
        <header>
          <h2 id="teacher-title">Send to Gemini for reference transcription</h2>
          <p className="muted">Cloud processing: the page images below leave this computer.</p>
        </header>
        <section className="modal-body">
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
          {!est ? (
            <p className="muted">Checking letters…</p>
          ) : report ? (
            <>
              <p>
                Transcribed <strong>{report.transcribed.length}</strong>, skipped {report.skipped.length}, failed {report.failed.length}. Results are
                raw drafts until a reviewer verifies them.
              </p>
              <ul className="skipped">
                {[...report.skipped, ...report.failed].map((b) => (
                  <li key={b.letter_id}>
                    <span className="mono">{b.letter_id}</span>: {b.reason}
                  </li>
                ))}
              </ul>
            </>
          ) : progress ? (
            <div aria-live="polite">
              <p>
                Sending {Math.min(progress.done + 1, progress.total)} of {progress.total}…
              </p>
              {progress.current.includes(":") && <p className="muted small">{progress.current}</p>}
              <progress max={progress.total} value={progress.done} />
            </div>
          ) : (
            <>
              <dl className="facts">
                <dt>Destination</dt>
                <dd className="mono">{est.endpoint}</dd>
                <dt>Model</dt>
                <dd className="mono">{est.model}</dd>
                <dt>Letters</dt>
                <dd>
                  {est.eligible.length} ({est.pages} page images, rotation and crop applied)
                </dd>
                <dt>Estimated input</dt>
                <dd>≈ {est.estimated_input_tokens.toLocaleString()} tokens (rough; actual usage is recorded)</dd>
              </dl>
              {est.blocked.length > 0 && (
                <>
                  <h3>Not included ({est.blocked.length})</h3>
                  <ul className="skipped">
                    {est.blocked.map((b) => (
                      <li key={b.letter_id}>
                        <span className="mono">{b.letter_id}</span>: {b.reason}
                      </li>
                    ))}
                  </ul>
                </>
              )}
              <label className="field">
                <span>Purpose</span>
                <input value={purpose} onChange={(e) => setPurpose(e.target.value)} />
              </label>
              <label className="field">
                <span>Authorized by</span>
                <input value={grantedBy} onChange={(e) => setGrantedBy(e.target.value)} />
              </label>
              <label className="check">
                <input type="checkbox" checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} />I confirm these letters may be sent
                to Google for this purpose under our approved terms.
              </label>
            </>
          )}
        </section>
        <footer>
          {progress ? (
            <button onClick={() => void api.cancelTeacher()}>Stop after current letter</button>
          ) : report ? (
            <button className="primary" onClick={() => onClose(true)}>
              Done
            </button>
          ) : (
            <>
              <button onClick={() => onClose(false)}>Cancel</button>
              <button className="primary" disabled={!canSend} onClick={send}>
                Send {est?.eligible.length ?? 0} letter(s)
              </button>
            </>
          )}
        </footer>
      </div>
    </div>
  );
}
