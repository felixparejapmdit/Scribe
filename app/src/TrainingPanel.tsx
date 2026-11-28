import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, type DatasetStatus, type ModelsOverview, type TrainOptions, type TrainingRun } from "./api";

const DEFAULTS: TrainOptions = { epochs: 6, batch: 4, accum: 4, lr: 3e-5, train_encoder: false, max_steps: 0 };

/** Starting, watching and exporting separate training runs. Output only ever becomes a candidate. */
export function TrainingPanel({ by, onRegistered }: { by: string; onRegistered: (o: ModelsOverview) => void }) {
  const [runs, setRuns] = useState<TrainingRun[]>([]);
  const [dataset, setDataset] = useState<DatasetStatus | null>(null);
  const [snapshot, setSnapshot] = useState<number | null>(null);
  const [opts, setOpts] = useState<TrainOptions>(DEFAULTS);
  const [error, setError] = useState<string | null>(null);

  const refresh = () => api.trainingRuns().then(setRuns).catch((e) => setError(errorText(e)));
  useEffect(() => {
    refresh();
    api.datasetStatus().then((d) => {
      setDataset(d);
      setSnapshot(d.snapshots.at(-1)?.version ?? null);
    });
    const un = listen("training-finished", () => refresh());
    const timer = setInterval(() => runs.some((r) => r.status === "running") && refresh(), 5000);
    return () => {
      clearInterval(timer);
      void un.then((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [runs.some((r) => r.status === "running")]);

  async function act<T>(f: () => Promise<T>, then: (v: T) => void) {
    setError(null);
    try {
      then(await f());
    } catch (e) {
      setError(errorText(e));
    }
  }
  const num = (k: "epochs" | "batch" | "accum" | "max_steps" | "lr", label: string, step = "1") => (
    <label className="field">
      <span>{label}</span>
      <input type="number" step={step} value={opts[k]} onChange={(e) => setOpts({ ...opts, [k]: Number(e.target.value) })} />
    </label>
  );
  const snap = dataset?.snapshots.find((s) => s.version === snapshot);

  return (
    <section className="card">
      <h2>Training</h2>
      <p className="muted small">
        Saving a correction, adding it to a dataset snapshot and training a new model are separate steps. Training runs as its own process on
        the GPU; its result is registered as a candidate and must pass graduation and be approved before it is used.
      </p>
      {error && <p className="inline-error">{error}</p>}
      <div className="field-grid">
        <label className="field">
          <span>Dataset snapshot</span>
          <select value={snapshot ?? ""} onChange={(e) => setSnapshot(Number(e.target.value))}>
            {dataset?.snapshots.map((s) => (
              <option key={s.version} value={s.version}>
                v{String(s.version).padStart(4, "0")}: {s.samples.train ?? 0} train / {s.samples.val ?? 0} val lines
              </option>
            ))}
          </select>
        </label>
        {num("epochs", "Epochs")}
        {num("batch", "Batch size")}
        {num("accum", "Gradient accumulation")}
        {num("lr", "Learning rate", "0.000001")}
        {num("max_steps", "Stop after steps (0 = no limit)")}
      </div>
      <label className="check">
        <input type="checkbox" checked={opts.train_encoder} onChange={(e) => setOpts({ ...opts, train_encoder: e.target.checked })} />
        Also train the image encoder (uses much more GPU memory)
      </label>
      <div className="row">
        <button
          className="primary"
          disabled={!snap || !(snap.samples.train && snap.samples.val) || runs.some((r) => r.status === "running")}
          onClick={() => act(() => api.startTraining(snapshot!, opts, by), setRuns)}
        >
          Start training run
        </button>
        {runs.some((r) => r.status === "running") && <button onClick={() => act(api.cancelTraining, setRuns)}>Stop training</button>}
      </div>
      {runs.map((r) => {
        const s = r.summary as { best_val_cer_strict?: number; peak_vram_gb?: number; duration_s?: number; synthetic_data?: boolean } | null;
        return (
          <details key={r.id} className="run" open={r.status === "running"}>
            <summary>
              Run #{r.id} on v{String(r.snapshot_version).padStart(4, "0")} · <strong>{r.status}</strong>
              {s?.best_val_cer_strict !== undefined && ` · validation CER ${(s.best_val_cer_strict * 100).toFixed(2)}%`}
              {s?.peak_vram_gb ? ` · peak VRAM ${s.peak_vram_gb.toFixed(2)} GB` : ""}
              {s?.synthetic_data && <span className="badge warn">synthetic</span>}
              {r.model_id && <span className="badge info">{r.model_id}</span>}
            </summary>
            <pre className="log">{r.log_tail || "(no output yet)"}</pre>
            {r.status === "completed" && !r.model_id && (
              <button onClick={() => act(() => api.exportTrainingRun(r.id, by), (o) => (onRegistered(o), refresh()))}>
                Export and register as candidate
              </button>
            )}
          </details>
        );
      })}
    </section>
  );
}
