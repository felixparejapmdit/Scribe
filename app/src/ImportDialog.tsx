import { useEffect, useRef } from "react";
import { formatBytes, type ImportReport, type Progress, type ScanPreview, type ScanStatus } from "./api";

const STATUS: Record<ScanStatus, string> = {
  new: "New",
  already_imported: "Already in library",
  duplicate_in_folder: "Duplicate",
  rejected: "Rejected",
};

interface Props {
  scan: ScanPreview;
  progress: Progress | null;
  report: ImportReport | null;
  onImport: () => void;
  onCancelImport: () => void;
  onClose: () => void;
}

export function ImportDialog({ scan, progress, report, onImport, onCancelImport, onClose }: Props) {
  const primary = useRef<HTMLButtonElement>(null);
  useEffect(() => primary.current?.focus(), [report, progress === null]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !progress && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [progress, onClose]);

  return (
    <div className="backdrop" role="dialog" aria-modal="true" aria-labelledby="import-title">
      <div className="modal import-modal">
        <header>
          <h2 id="import-title">Import letters</h2>
          <p className="muted" title={scan.folder}>{scan.folder}</p>
        </header>

        {report ? (
          <section className="modal-body">
            <p>
              Imported <strong>{report.imported.length}</strong> file(s):{" "}
              {report.imported.reduce((n, s) => n + s.pages, 0)} pages,{" "}
              {report.imported.reduce((n, s) => n + s.letters, 0)} proposed letters. Every proposal starts unapproved.
            </p>
            {report.skipped.length > 0 && (
              <>
                <h3>Not imported ({report.skipped.length})</h3>
                <ul className="skipped">
                  {report.skipped.map((s) => (
                    <li key={s.name}>
                      <strong>{s.name}</strong>: {s.reason}
                    </li>
                  ))}
                </ul>
              </>
            )}
          </section>
        ) : progress ? (
          <section className="modal-body" aria-live="polite">
            <p>
              Importing {Math.min(progress.done + 1, progress.total)} of {progress.total}
              {progress.current && <>: {progress.current}</>}
            </p>
            <progress max={progress.total} value={progress.done} />
          </section>
        ) : (
          <section className="modal-body">
            <p>
              <strong>{scan.new_count}</strong> new file(s), {formatBytes(scan.new_bytes)}. Files are copied into the
              Scribe library read-only; your originals are not changed and nothing leaves this computer.
            </p>
            <div className="table-scroll">
              <table>
                <thead>
                  <tr>
                    <th>File</th>
                    <th>Size</th>
                    <th>Status</th>
                  </tr>
                </thead>
                <tbody>
                  {scan.files.map((f) => (
                    <tr key={f.path} className={`status-${f.status}`}>
                      <td>{f.name}</td>
                      <td className="num">{formatBytes(f.size)}</td>
                      <td>
                        {STATUS[f.status]}
                        {f.note && <span className="muted"> · {f.note}</span>}
                      </td>
                    </tr>
                  ))}
                  {scan.files.length === 0 && (
                    <tr>
                      <td colSpan={3} className="muted">
                        No PDF, PNG, JPEG or TIFF files in this folder.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </section>
        )}

        <footer>
          {report ? (
            <button ref={primary} className="primary" onClick={onClose}>
              Done
            </button>
          ) : progress ? (
            <button ref={primary} onClick={onCancelImport}>
              Stop after current file
            </button>
          ) : (
            <>
              <button onClick={onClose}>Cancel</button>
              <button ref={primary} className="primary" disabled={scan.new_count === 0} onClick={onImport}>
                Import {scan.new_count} file(s)
              </button>
            </>
          )}
        </footer>
      </div>
    </div>
  );
}
