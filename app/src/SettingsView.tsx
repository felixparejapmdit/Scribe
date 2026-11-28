import { useEffect, useState, type ReactNode } from "react";
import { api, errorText, type TeacherConfig, type TeacherSettings } from "./api";

interface Props {
  dataRoot: string;
  onTeacherChange: (s: TeacherSettings) => void;
  /** Further sections (storage, backup) added by later milestones. */
  children?: ReactNode;
}

export function SettingsView({ dataRoot, onTeacherChange, children }: Props) {
  const [settings, setSettings] = useState<TeacherSettings | null>(null);
  const [config, setConfig] = useState<TeacherConfig | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [key, setKey] = useState("");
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

  if (!settings || !config) return <p className="muted">{error ?? "Loading settings…"}</p>;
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
    <div className="settings">
      <h1>Settings</h1>
      {message && <p className="inline-ok">{message}</p>}
      {error && (
        <p className="inline-error" role="alert">
          {error}
        </p>
      )}

      <section className="card">
        <h2>Library</h2>
        <p>
          Private data folder: <span className="mono">{dataRoot}</span>
        </p>
        <p className="muted small">Originals, the database and caches stay on this computer. Set SCRIBE_DATA before starting Scribe to use another folder.</p>
      </section>

      <section className="card">
        <h2>Cloud reference transcription (Gemini)</h2>
        <p className="muted">
          Used only to build the reference dataset and the baseline the local model must match. Ordinary transcription never needs it. Each batch
          needs your explicit approval, and only letters with approved boundaries can be sent.
        </p>
        <p className="inline-warn">
          Before enabling: confirm the organization and the letters' owners allow sending them to Google, review the Gemini API terms and data
          retention, and use a paid-tier key (on the unpaid tier, Google may use inputs to improve its products).
        </p>
        <label className="check">
          <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
          Allow sending approved letters to Gemini after per-batch confirmation
        </label>
        <div className="field-grid">
          {field("model", "Model ID")}
          {field("base_url", "Endpoint base URL")}
          {field("max_attempts", "Attempts per letter", "number")}
          {field("timeout_secs", "Timeout (seconds)", "number")}
        </div>
        <p className="muted small mono">{settings.endpoint}</p>
        <button className="primary" onClick={() => save(() => api.saveTeacherSettings(enabled, config), "Cloud settings saved.")}>
          Save cloud settings
        </button>

        <h3>API key</h3>
        <p className="muted small">
          {settings.key_source ? `A key is available from: ${settings.key_source}.` : "No key stored."} Keys are kept in Windows Credential Manager,
          never in the Scribe database, logs or repository.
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
      {children}
    </div>
  );
}
