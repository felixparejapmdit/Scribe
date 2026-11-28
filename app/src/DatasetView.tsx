import { useEffect, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { api, errorText, type DatasetStatus } from "./api";

export function DatasetView({ user }: { user: string }) {
  const [st, setSt] = useState<DatasetStatus | null>(null);
  const [by, setBy] = useState(user);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.datasetStatus().then(setSt).catch((e) => setError(errorText(e)));
  }, []);
  useEffect(() => setBy((b) => b || user), [user]);

  async function snapshot() {
    setBusy(true);
    setError(null);
    try {
      setSt(await api.createSnapshot(by));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  if (!st) return <p className="muted">{error ?? "Loading dataset…"}</p>;
  const stat = (label: string, value: number, hint?: string) => (
    <div className="stat" title={hint}>
      <span className="stat-value">{value}</span>
      <span className="stat-label">{label}</span>
    </div>
  );
  const latest = st.snapshots.at(-1);

  return (
    <div className="dataset">
      <h1>Dataset</h1>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      <section className="card">
        <h2>Letters</h2>
        <button
          className="float-right"
          onClick={async () => {
            const path = await save({ title: "Export library as CSV", defaultPath: "scribe-library.csv", filters: [{ name: "CSV", extensions: ["csv"] }] });
            if (path) api.exportLibraryCsv(path).catch((e) => setError(errorText(e)));
          }}
        >
          Export library CSV…
        </button>
        <div className="stats">
          {stat("letters", st.letters)}
          {stat("boundaries approved", st.approved)}
          {stat("no transcript", st.no_transcript)}
          {stat("machine draft only", st.machine_draft_only, "Gemini or local output not yet reviewed: never used as training targets")}
          {stat("human verified", st.human_verified)}
          {stat("rejected / ambiguous", st.rejected_or_ambiguous)}
          {stat("training permitted", st.training_allowed)}
        </div>
        <p className="muted small">
          Splits (by writer group, or by letter when the writer is unknown; permanent once assigned):{" "}
          {Object.keys(st.splits).length ? Object.entries(st.splits).map(([k, v]) => `${k} ${v}`).join(" · ") : "none assigned yet"}
        </p>
      </section>

      <section className="card">
        <h2>Snapshots</h2>
        <p className="muted">
          A snapshot freezes every eligible line image and its verified text into a new numbered folder. Eligible: approved boundaries, latest
          human review verified or corrected, a reviewer-saved line layout matching the transcript, and training permission (not needed for the
          evaluation-only test split). Lines with [illegible] are left out.
        </p>
        <div className="row">
          <input value={by} onChange={(e) => setBy(e.target.value)} aria-label="Created by" placeholder="Created by" />
          <button className="primary" onClick={snapshot} disabled={busy || !by.trim()}>
            {busy ? "Creating…" : "Create snapshot"}
          </button>
        </div>
        {latest && latest.samples.train + latest.samples.val + latest.samples.test === 0 && (
          <p className="inline-warn">The latest snapshot has no samples. Verify transcripts and save line layouts first.</p>
        )}
        <table>
          <thead>
            <tr>
              <th>Version</th>
              <th>Created</th>
              <th className="num">Train</th>
              <th className="num">Val</th>
              <th className="num">Test</th>
              <th className="num">Excluded</th>
              <th>Content hash</th>
            </tr>
          </thead>
          <tbody>
            {[...st.snapshots].reverse().map((s) => (
              <tr key={s.version}>
                <td>v{String(s.version).padStart(4, "0")}</td>
                <td>{s.created_at.slice(0, 16).replace("T", " ")}</td>
                <td className="num">{s.samples.train ?? 0}</td>
                <td className="num">{s.samples.val ?? 0}</td>
                <td className="num">{s.samples.test ?? 0}</td>
                <td className="num">
                  {s.excluded.length > 0 ? (
                    <details>
                      <summary>{s.excluded.length}</summary>
                      <ul className="skipped">
                        {s.excluded.map((e, i) => (
                          <li key={i}>
                            <span className="mono">{e.letter_id}</span>
                            {e.line ? ` line ${e.line}` : ""}: {e.reason}
                          </li>
                        ))}
                      </ul>
                    </details>
                  ) : (
                    0
                  )}
                </td>
                <td className="mono" title={s.dir}>
                  {s.manifest_sha256.slice(0, 12)}
                </td>
              </tr>
            ))}
            {st.snapshots.length === 0 && (
              <tr>
                <td colSpan={7} className="muted">
                  No snapshots yet.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </section>
    </div>
  );
}
