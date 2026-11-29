import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, type InferenceReport, type Progress } from "./api";

interface Props {
  letters: string[];
  /** null = the active model. */
  model: string | null;
  experimental: boolean;
  onClose: (changed: boolean) => void;
}

/** Runs local (offline) transcription with progress and cancellation. Nothing leaves the computer. */
export function LocalDialog({ letters, model, experimental, onClose }: Props) {
  const [progress, setProgress] = useState<Progress | null>({ done: 0, total: letters.length, current: "" });
  const [report, setReport] = useState<InferenceReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const un = listen<Progress>("local-progress", (e) => setProgress(e.payload));
    api
      .localTranscribe(letters, model, experimental)
      .then(setReport)
      .catch((e) => setError(errorText(e)))
      .finally(() => setProgress(null));
    return () => void un.then((f) => f());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <div className="backdrop" role="dialog" aria-modal="true" aria-labelledby="local-title">
      <div className="modal teacher-modal">
        <header>
          <h2 id="local-title">Local transcription{experimental ? " (experimental model)" : ""}</h2>
          <p className="muted">
            Runs on this computer only. Results are drafts until a reviewer verifies them. Pages without saved lines use automatic line
            detection: for the best result, check and save the lines on the Transcript tab first.
          </p>
          {model?.startsWith("builtin-") && (
            <p className="inline-warn">
              Built-in base model (Microsoft TrOCR): a placeholder trained only on English handwriting. On Tagalog letters it mostly produces
              English words, so use it to test the workflow, not as a draft to correct. The production model will be trained on verified letters.
            </p>
          )}
        </header>
        <section className="modal-body" aria-live="polite">
          {error && <p className="inline-error">{error}</p>}
          {progress && (
            <>
              <p>
                Transcribing letter {Math.min(progress.done + 1, progress.total)} of {progress.total}… (loading the model can take a moment)
              </p>
              <progress max={progress.total} value={progress.done} />
            </>
          )}
          {report && (
            <>
              <p>
                Transcribed <strong>{report.transcribed.length}</strong> letter(s), {report.pages} page{report.pages === 1 ? "" : "s"}, {report.lines}{" "}
                line{report.lines === 1 ? "" : "s"} in{" "}
                {report.seconds.toFixed(1)} s{report.lines ? ` (${(report.seconds / report.lines).toFixed(2)} s per line on CPU)` : ""}.
                {report.cancelled > 0 && ` ${report.cancelled} not started (stopped).`}
              </p>
              {report.failed.length > 0 && (
                <ul className="skipped">
                  {report.failed.map(([l, r]) => (
                    <li key={l}>
                      <span className="mono">{l}</span>: {r}
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}
        </section>
        <footer>
          {progress ? (
            <button onClick={() => void api.cancelLocal()}>Stop after current line</button>
          ) : (
            <button className="primary" onClick={() => onClose(!!report)}>
              Done
            </button>
          )}
        </footer>
      </div>
    </div>
  );
}
