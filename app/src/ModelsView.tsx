import { useEffect, useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { LocalDialog } from "./LocalDialog";
import { TrainingPanel } from "./TrainingPanel";
import { api, errorText, type GraduationConfig, type GraduationReport, type ModelsOverview, type Rates, type SideBySide } from "./api";

const pct = (r: Rates | null | undefined, k: "cer" | "wer" | "exact") => (r ? `${(r[k] * 100).toFixed(2)}%` : "—");

function Comparison({ label, s }: { label: string; s: SideBySide }) {
  return (
    <tr>
      <th>{label}</th>
      {(["student", "teacher", "previous"] as const).map((k) => (
        <td key={k} className="num">
          {pct(s[k], "cer")} / {pct(s[k], "wer")}
        </td>
      ))}
    </tr>
  );
}

export function ReportView({ report }: { report: GraduationReport }) {
  return (
    <div className="report">
      <p className={report.passed ? "inline-ok" : "inline-error"}>
        {report.passed ? "Passed every graduation check." : "Did not pass graduation."} {report.test_letters} held-out letters, {report.test_lines} lines ·{" "}
        {report.normalization} · {report.created_at.slice(0, 16).replace("T", " ")}
      </p>
      <table>
        <thead>
          <tr>
            <th>CER / WER on the same pages</th>
            <th className="num">This model</th>
            <th className="num">Gemini</th>
            <th className="num">Active model{report.previous_model ? ` (${report.previous_model})` : ""}</th>
          </tr>
        </thead>
        <tbody>
          <Comparison label="Original text" s={report.strict} />
          <Comparison label="Normalized" s={report.normalized} />
          {Object.entries(report.by_category).map(([k, v]) => (
            <Comparison key={k} label={k} s={v} />
          ))}
        </tbody>
      </table>
      <ul className="checks">
        {report.checks.map((c) => (
          <li key={c.name} className={c.passed ? "ok" : "bad"}>
            {c.passed ? "✓" : "✗"} <strong>{c.name}</strong>: {c.detail}
          </li>
        ))}
      </ul>
    </div>
  );
}

export function ModelsView({ user, onActiveChange, children }: { user: string; onActiveChange?: (id: string | null) => void; children?: ReactNode }) {
  const [ov, setOv] = useState<ModelsOverview | null>(null);
  const [cfg, setCfg] = useState<GraduationConfig | null>(null);
  const [by, setBy] = useState(user);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reports, setReports] = useState<Record<string, GraduationReport>>({});
  const [localJob, setLocalJob] = useState<{ letters: string[]; model: string; experimental: boolean } | null>(null);

  const apply = (o: ModelsOverview) => {
    setOv(o);
    onActiveChange?.(o.active);
    setCfg(o.config);
  };
  useEffect(() => {
    api.modelsOverview().then(apply).catch((e) => setError(errorText(e)));
  }, []);
  useEffect(() => setBy((b) => b || user), [user]);

  async function act<T>(label: string, f: () => Promise<T>, then?: (v: T) => void) {
    setBusy(label);
    setError(null);
    try {
      const v = await f();
      then?.(v);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  if (!ov || !cfg) return <p className="muted">{error ?? "Loading models…"}</p>;
  const num = (k: keyof GraduationConfig, label: string, step = "0.01") => (
    <label className="field">
      <span>{label}</span>
      <input type="number" step={step} value={Number(cfg[k])} onChange={(e) => setCfg({ ...cfg, [k]: Number(e.target.value) })} />
    </label>
  );

  return (
    <div className="models">
      <h1>Models</h1>
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      <section className="card">
        <h2>Local transcription model</h2>
        <p>
          Active: <strong className="mono">{ov.active ?? "none"}</strong>
        </p>
        <p className="muted small">
          {ov.builtin ? (
            <>
              Built-in: <span className="mono">{ov.builtin}</span> (microsoft/trocr-base-handwritten, MIT licence, shipped with Scribe).
              {!ov.active && " Until a model passes graduation and is approved, it transcribes in experimental mode."} It is a placeholder
              trained only on English handwriting: on Tagalog letters it mostly produces English words. It is never the production model as is.
            </>
          ) : (
            "The built-in model is not installed (run scripts/fetch-model.ps1 in a development checkout)."
          )}
        </p>
        <p className="muted small">
          Only a model that passed graduation and was approved by a person can become active. The previously active model stays available for
          rollback.
        </p>
        <div className="row">
          <input value={by} onChange={(e) => setBy(e.target.value)} aria-label="Your name" placeholder="Your name" />
          <button
            disabled={!!busy || !by.trim()}
            onClick={async () => {
              const dir = await open({ directory: true, title: "Choose an exported model package (folder with model.json)" });
              if (typeof dir === "string") act("register", () => api.registerModel(dir, by), apply);
            }}
          >
            Register model package…
          </button>
          <button disabled={!!busy || !ov.active} onClick={() => act("rollback", () => api.rollbackModel(by), apply)}>
            Roll back to previous model
          </button>
        </div>
        {children}
      </section>

      <TrainingPanel by={by} onRegistered={apply} />

      {ov.models.map((m) => {
        const report = reports[m.id] ?? m.latest_report;
        const val = (m.training as { best_val_cer_strict?: number }).best_val_cer_strict;
        return (
          <section key={m.id} className="card">
            <h2>
              <span className="mono">{m.id}</span>{" "}
              <span className={m.status === "approved" ? "badge ok" : m.status === "rejected" ? "badge bad" : "badge info"}>{m.status}</span>
              {m.active && <span className="badge ok">active</span>}
              {m.synthetic_data && <span className="badge warn">synthetic training data</span>}
            </h2>
            <p className="muted small">
              Base {m.base} · dataset {m.snapshot_sha256.slice(0, 12)} · registered {m.registered_at.slice(0, 16).replace("T", " ")}
              {val !== undefined && <> · validation CER {(val * 100).toFixed(2)}% (validation only, not a graduation result)</>}
            </p>
            {report ? <ReportView report={report} /> : <p className="muted">Not evaluated yet. Transcribe the test letters with this model first.</p>}
            <div className="row">
              <button
                disabled={!!busy || m.status === "rejected"}
                title="Graduation compares this model's transcriptions of the held-out test letters"
                onClick={() =>
                  act("test-ids", api.testLetterIds, (ids) =>
                    ids.length ? setLocalJob({ letters: ids, model: m.id, experimental: !m.active }) : setError("No verified test letters yet."),
                  )
                }
              >
                Transcribe test letters
              </button>
              <button disabled={!!busy} onClick={() => act(`grad-${m.id}`, () => api.graduateModel(m.id, by), (r) => setReports({ ...reports, [m.id]: r }))}>
                {busy === `grad-${m.id}` ? "Evaluating…" : "Run graduation evaluation"}
              </button>
              <button
                className="primary approve"
                disabled={!!busy || !report?.passed || m.active || !by.trim()}
                title={report?.passed ? "" : "Requires a passing graduation report"}
                onClick={() => act("approve", () => api.approveModel(m.id, by), apply)}
              >
                Approve and activate
              </button>
              {!m.active && m.status !== "rejected" && (
                <button disabled={!!busy} onClick={() => act("reject", () => api.rejectModel(m.id, by, "rejected in model review"), apply)}>
                  Reject
                </button>
              )}
            </div>
          </section>
        );
      })}

      {localJob && <LocalDialog {...localJob} onClose={() => setLocalJob(null)} />}

      <section className="card">
        <h2>Graduation criteria</h2>
        <p className="muted small">Agree these with the project owner before evaluating on the locked test set. Defaults are deliberately strict placeholders.</p>
        <div className="field-grid">
          {num("max_cer", "Maximum CER (0–1)")}
          {num("max_wer", "Maximum WER (0–1)")}
          {num("teacher_margin", "Allowed CER above Gemini (0 = meet or beat)")}
          {num("max_category_regression", "Allowed category regression vs active model")}
          {num("min_test_letters", "Minimum test letters", "1")}
          {num("min_test_lines", "Minimum test lines", "1")}
        </div>
        <label className="check">
          <input type="checkbox" checked={cfg.require_teacher_baseline} onChange={(e) => setCfg({ ...cfg, require_teacher_baseline: e.target.checked })} />
          Require a Gemini baseline on every test letter
        </label>
        <button onClick={() => act("cfg", () => api.saveGraduationConfig(cfg), apply)}>Save criteria</button>
      </section>
    </div>
  );
}
