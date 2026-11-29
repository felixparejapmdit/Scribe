import { useEffect, useState, type ReactNode } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { api, errorText, type TeacherConfig, type TeacherSettings } from "./api";

interface Props {
  dataRoot: string;
  onTeacherChange: (s: TeacherSettings) => void;
  /** Further sections (storage, backup) added by later milestones. */
  children?: ReactNode;
}

export function SettingsView({ dataRoot, onTeacherChange, children }: Props) {
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="settings">
      <h1>Settings</h1>
      <section className="card">
        <h2>Library</h2>
        <button
          className="float-right"
          onClick={async () => {
            const path = await save({ title: "Export library as CSV", defaultPath: "scribe-library.csv", filters: [{ name: "CSV", extensions: ["csv"] }] });
            if (path) api.exportLibraryCsv(path).catch((e) => setError(errorText(e)));
          }}
        >
          Export library CSV…
        </button>
        <p>
          Private data folder: <span className="mono">{dataRoot}</span>
        </p>
        <p className="muted small">Originals, the database and caches stay on this computer. Set SCRIBE_DATA before starting Scribe to use another folder.</p>
        {error && (
          <p className="inline-error" role="alert">
            {error}
          </p>
        )}
      </section>
      {__STUDIO__ && <CloudSettings onTeacherChange={onTeacherChange} />}
      {children}
    </div>
  );
}

/** Studio only (directive Amendment 1): the production build has no cloud teacher. */
function CloudSettings({ onTeacherChange }: { onTeacherChange: (s: TeacherSettings) => void }) {
  const [settings, setSettings] = useState<TeacherSettings | null>(null);
  const [config, setConfig] = useState<TeacherConfig | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [key, setKey] = useState("");
  const [checking, setChecking] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const apply = (s: TeacherSettings) => {
    setSettings(s);
    setConfig(s.config);
    setEnabled(s.enabled);
    onTeacherChange(s);
  };
  useEffect(() => {
    api.teacherSettings().then(apply).catch((e) => setError(errorText(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function save(action: () => Promise<TeacherSettings>, done: string) {
    setError(null);
    setMessage(null);
    try {
      apply(await action());
      setMessage(done);
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!settings || !config) return <p className="muted">{error ?? "Loading cloud settings…"}</p>;
  const field = (k: keyof TeacherConfig, label: string, type = "text") => (
    <label className="field">
      <span>{label}</span>
      <input
        type={type}
        value={String(config[k])}
        onChange={(e) => setConfig({ ...config, [k]: type === "number" ? Number(e.target.value) : e.target.value })}
      />
    </label>
  );

  return (
    <section className="card">
      <h2>Cloud reference transcription (pre-production)</h2>
      {message && <p className="inline-ok">{message}</p>}
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}
      <p className="muted">
        Used only in Scribe Studio, to draft reference transcriptions for the dataset with a Gemini batch or an Antigravity Desktop export. The
        production app never uses it. Each batch needs your explicit approval, and only letters with approved boundaries can be sent.
      </p>
      <p className="inline-warn">
        Before enabling: confirm the organization and the letters' owners allow sending them to Google (the Gemini API, or Antigravity Desktop and
        its models), review the terms and data retention, and use a paid-tier key (on the unpaid tier, Google may use inputs to improve its
        products).
      </p>
      <label className="check">
        <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
        Allow sending approved letters to Gemini, or exporting them for Antigravity, after per-batch confirmation
      </label>
      <div className="field-grid">
        {field("model", "Model ID")}
        {field("base_url", "Endpoint base URL")}
        {field("max_attempts", "Attempts per letter", "number")}
        {field("timeout_secs", "Timeout (seconds)", "number")}
        <label className="field">
          <span>First retry wait (seconds; doubles each retry, longer if Google asks)</span>
          <input type="number" min={1} max={300} value={config.backoff_ms / 1000} onChange={(e) => setConfig({ ...config, backoff_ms: Math.round(Number(e.target.value) * 1000) })} />
        </label>
      </div>
      <p className="muted small mono">{settings.endpoint}</p>
      <div className="row">
        <button className="primary" onClick={() => save(() => api.saveTeacherSettings(enabled, config), "Cloud settings saved.")}>
          Save cloud settings
        </button>
        <button
          disabled={checking}
          title="Sends one line of plain text to the model above. No letter is sent."
          onClick={async () => {
            setChecking(true);
            setError(null);
            setMessage(null);
            try {
              setMessage(`Connection works. ${await api.checkTeacherConnection(config)}`);
            } catch (e) {
              setError(errorText(e));
            } finally {
              setChecking(false);
            }
          }}
        >
          {checking ? "Checking…" : "Check connection (no letter sent)"}
        </button>
      </div>
      <p className="muted small">If Google reports "high demand" (HTTP 503), wait and try again, or choose another model ID listed in the Gemini documentation.</p>

      <h3>API key (optional)</h3>
      <p className="muted small">
        {settings.key_source ? `A key is available from: ${settings.key_source}.` : "No key stored."} Scribe works without a key: Transcribe
        locally uses the built-in model on this computer, and you can always type a transcript. A key is needed only to request Gemini reference
        transcripts. Keys are kept in Windows Credential Manager, never in the Scribe database, logs or repository.
      </p>
      <div className="row">
        <input type="password" value={key} onChange={(e) => setKey(e.target.value)} placeholder="Paste a Gemini API key" autoComplete="off" aria-label="Gemini API key" />
        <button
          disabled={!key.trim()}
          onClick={() =>
            save(async () => {
              const s = await api.saveApiKey(key);
              setKey("");
              return s;
            }, "Key stored in Windows Credential Manager.")
          }
        >
          Store key
        </button>
        <button onClick={() => save(() => api.saveApiKey(""), "Stored key removed.")}>Remove stored key</button>
      </div>
    </section>
  );
}
