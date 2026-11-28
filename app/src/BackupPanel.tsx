import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorText, formatBytes } from "./api";

/** Backups with checksums, verification, and restore into a new empty folder. */
export function BackupPanel({ user }: { user: string }) {
  const [by, setBy] = useState(user);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [warning, setWarning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function run(f: () => Promise<void>) {
    setBusy(true);
    setError(null);
    setMessage(null);
    setWarning(null);
    try {
      await f();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  const pick = (title: string) => open({ directory: true, title }).then((p) => (typeof p === "string" ? p : null));

  return (
    <section className="card">
      <h2>Backup and restore</h2>
      <p className="muted small">
        A backup holds the database, original files, dataset snapshots and registered models, each with a checksum. Keep backups on another drive:
        a copy on the same drive does not survive a drive failure.
      </p>
      {message && <p className="inline-ok">{message}</p>}
      {warning && <p className="inline-warn">{warning}</p>}
      {error && <p className="inline-error">{error}</p>}
      <div className="row">
        <input value={by} onChange={(e) => setBy(e.target.value)} aria-label="Your name" placeholder="Your name" />
        <button
          className="primary"
          disabled={busy || !by.trim()}
          onClick={() =>
            run(async () => {
              const dest = await pick("Choose where to save the backup (preferably another drive)");
              if (!dest) return;
              const b = await api.createBackup(dest, by);
              setMessage(`Backup saved: ${b.dir} (${b.files} files, ${formatBytes(b.bytes)}).`);
              setWarning(b.warning);
            })
          }
        >
          {busy ? "Working…" : "Back up now…"}
        </button>
        <button
          disabled={busy}
          onClick={() =>
            run(async () => {
              const dir = await pick("Choose a Scribe backup folder to verify");
              if (!dir) return;
              const v = await api.verifyBackup(dir);
              setMessage(`Backup is intact: ${v.files} files match their checksums (made ${v.created_at.slice(0, 16).replace("T", " ")} by ${v.created_by}).`);
            })
          }
        >
          Verify a backup…
        </button>
        <button
          disabled={busy}
          onClick={() =>
            run(async () => {
              const dir = await pick("Choose the Scribe backup folder to restore");
              if (!dir) return;
              const target = await pick("Choose an EMPTY folder to restore into");
              if (!target) return;
              const root = await api.restoreBackup(dir, target);
              setMessage(`Restored and verified into ${root}. Restart Scribe to open it; your current folder was not changed.`);
            })
          }
        >
          Restore…
        </button>
      </div>
    </section>
  );
}
