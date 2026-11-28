import { useEffect, useState } from "react";
import { api, errorText, formatBytes, type Usage } from "./api";

export function StoragePanel() {
  const [u, setU] = useState<Usage | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.storageUsage().then(setU).catch((e) => setError(errorText(e)));
  }, []);
  if (!u) return <section className="card">{error ?? "Measuring storage…"}</section>;
  return (
    <section className="card">
      <h2>Storage</h2>
      {u.warnings.map((w) => (
        <p key={w} className="inline-warn">
          {w}
        </p>
      ))}
      <p>
        Scribe uses <strong>{formatBytes(u.total)}</strong> of its {formatBytes(u.budget)} budget · {formatBytes(u.free)} free on this drive
        (heavy jobs stop below {formatBytes(u.reserve)}).
      </p>
      <div className="bar" aria-hidden>
        <span style={{ width: `${Math.min(100, (u.total / u.budget) * 100)}%` }} />
      </div>
      <table>
        <tbody>
          {u.categories.map(([k, v]) => (
            <tr key={k}>
              <td>{k}</td>
              <td className="num">{formatBytes(v)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="muted small">Only the render cache can be cleared here; originals, datasets, models and backups are never deleted automatically.</p>
      <button onClick={() => api.clearCache().then(setU).catch((e) => setError(errorText(e)))}>Clear render cache</button>
    </section>
  );
}
