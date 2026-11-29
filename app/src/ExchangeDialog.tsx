import { useEffect, useState } from "react";
import { api, errorText, type Estimate, type ExportSummary } from "./api";

interface Props {
  letters: string[];
  user: string;
  onClose: () => void;
}

/** Studio only (directive Amendment 1, M11): writes an exchange folder for Antigravity Desktop after explicit authorization. */
export function ExchangeDialog({ letters, user, onClose }: Props) {
  const [est, setEst] = useState<Estimate | null>(null);
  const [purpose, setPurpose] = useState("Draft transcriptions for the Scribe training and evaluation dataset");
  const [grantedBy, setGrantedBy] = useState(user);
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<ExportSummary | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.exchangeEstimate(letters, false).then(setEst).catch((e) => setError(errorText(e)));
  }, [letters]);

  async function exportBatch() {
    if (!est) return;
    setBusy(true);
    setError(null);
    try {
      setDone(await api.exchangeExport(est.eligible, purpose, grantedBy, false));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const canExport = !!est && est.eligible.length > 0 && confirmed && !!purpose.trim() && !!grantedBy.trim() && !busy;

  return (
    <div className="backdrop" role="dialog" aria-modal="true" aria-labelledby="exchange-title">
      <div className="modal teacher-modal">
        <header>
          <h2 id="exchange-title">Export for Antigravity Desktop</h2>
          <p className="muted">Antigravity sends what it reads to Google's models, so this is a cloud transfer, just like a Gemini batch.</p>
        </header>
        <section className="modal-body">
          {error && (
            <p className="inline-error" role="alert">
              {error}
            </p>
          )}
          {!est ? (
            <p className="muted">Checking letters…</p>
          ) : done ? (
            <>
              <p>
                Exported <strong>{done.letters}</strong> letter(s): {done.pages} page images and {done.lines} line images.
              </p>
              <p className="mono small">{done.dir}</p>
              <ol>
                <li>Open this folder in Antigravity Desktop.</li>
                <li>
                  Ask its agent to follow <span className="mono">INSTRUCTIONS.md</span>. It writes <span className="mono">transcripts.json</span> into the same
                  folder.
                </li>
                <li>
                  In Scribe Studio, open <strong>Dataset → Import Antigravity results</strong> and choose this folder.
                </li>
              </ol>
              <p className="muted small">Imported transcriptions are drafts: a reviewer checks every line before any of them is used for training.</p>
            </>
          ) : (
            <>
              <dl className="facts">
                <dt>Destination</dt>
                <dd>Antigravity Desktop, through a folder inside the private data folder</dd>
                <dt>Letters</dt>
                <dd>
                  {est.eligible.length} ({est.pages} page images with rotation and crop applied, plus one image per detected line)
                </dd>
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
                <input type="checkbox" checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} />I confirm these letters may be processed by
                Antigravity Desktop and Google's models for this purpose, under our approved terms.
              </label>
            </>
          )}
        </section>
        <footer>
          {done ? (
            <button className="primary" onClick={onClose}>
              Done
            </button>
          ) : (
            <>
              <button onClick={onClose}>Cancel</button>
              <button className="primary" disabled={!canExport} onClick={exportBatch}>
                {busy ? "Exporting…" : `Export ${est?.eligible.length ?? 0} letter(s)`}
              </button>
            </>
          )}
        </footer>
      </div>
    </div>
  );
}
