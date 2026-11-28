import { useEffect, useState } from "react";
import { api, errorText, type LetterMeta } from "./api";

const CATEGORIES = ["style", "language", "condition"] as const;

/** Per-letter dataset settings: pseudonymous writer group, labels and training permission. */
export function LetterMetaPanel({ letterId, reviewer }: { letterId: string; reviewer: string }) {
  const [meta, setMeta] = useState<LetterMeta | null>(null);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setMeta(null);
    api.letterMeta(letterId).then(setMeta).catch((e) => setError(errorText(e)));
  }, [letterId]);

  if (!meta) return null;
  const edit = (m: Partial<LetterMeta>) => {
    setMeta({ ...meta, ...m });
    setSaved(false);
  };
  async function save() {
    setError(null);
    try {
      setMeta(await api.saveLetterMeta(letterId, meta!, reviewer));
      setSaved(true);
    } catch (e) {
      setError(errorText(e));
    }
  }

  return (
    <details className="meta-panel">
      <summary>
        Dataset settings
        {meta.split && <span className="badge info">{meta.split} split</span>}
        {meta.training_allowed ? <span className="badge ok">training permitted</span> : <span className="badge">no training permission</span>}
      </summary>
      {error && <p className="inline-error">{error}</p>}
      <div className="field-grid">
        <label className="field">
          <span>Writer group (pseudonymous, e.g. W-012)</span>
          <input
            value={meta.writer_group ?? ""}
            disabled={!!meta.split}
            title={meta.split ? "Fixed after the letter was assigned to a split" : undefined}
            onChange={(e) => edit({ writer_group: e.target.value || null })}
          />
        </label>
        {CATEGORIES.map((c) => (
          <label key={c} className="field">
            <span>{c[0].toUpperCase() + c.slice(1)}</span>
            <input
              value={meta.categories[c] ?? ""}
              onChange={(e) => {
                const categories = { ...meta.categories, [c]: e.target.value };
                if (!e.target.value) delete categories[c];
                edit({ categories });
              }}
            />
          </label>
        ))}
      </div>
      <label className="check">
        <input type="checkbox" checked={meta.training_allowed} onChange={(e) => edit({ training_allowed: e.target.checked })} />
        The owner permits this letter to be used for model training (separate from permission to transcribe it).
      </label>
      <button onClick={save}>{saved ? "Saved" : "Save dataset settings"}</button>
    </details>
  );
}
