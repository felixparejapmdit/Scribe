import { useEffect, useMemo, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, type ImportReport, type LetterView, type Library, type Progress, type ScanPreview, type TeacherSettings } from "./api";
import { DatasetView } from "./DatasetView";
import { ExchangeDialog } from "./ExchangeDialog";
import { ImportDialog } from "./ImportDialog";
import { LocalDialog } from "./LocalDialog";
import { ModelsView } from "./ModelsView";
import { StoragePanel } from "./StoragePanel";
import { BackupPanel } from "./BackupPanel";
import { PagesView } from "./PagesView";
import { SettingsView } from "./SettingsView";
import { localStorageGet, localStorageSet } from "./TranscriptView";
import { TeacherDialog } from "./TeacherDialog";
import { TranscriptView } from "./TranscriptView";

type View = "letters" | "dataset" | "models" | "settings";
// Dataset and Models are Studio tools (directive Amendment 1); the production build has neither.
const VIEWS: View[] = __STUDIO__ ? ["letters", "dataset", "models", "settings"] : ["letters", "settings"];
type Tab = "pages" | "transcript";
type Filter = "all" | "review" | "approved";

function letterLabel(l: LetterView) {
  const first = l.pages[0];
  const last = l.pages[l.pages.length - 1];
  if (l.pages.some((p) => p.source_name !== first.source_name)) return `${l.pages.length} pages, several files`;
  const range = l.pages.length > 1 ? `pp. ${first.page_number}–${last.page_number}` : `p. ${first.page_number}`;
  return `${first.source_name} · ${range}`;
}

const TRANSCRIPT_BADGE: Record<string, [string, string]> = {
  raw: ["Draft", "badge info"],
  verified: ["Verified", "badge ok"],
  corrected: ["Corrected", "badge ok"],
  rejected: ["Rejected", "badge bad"],
  ambiguous: ["Ambiguous", "badge warn"],
};

export default function App() {
  const [lib, setLib] = useState<Library | null>(null);
  const [info, setInfo] = useState({ data_root: "", user: "" });
  const [teacher, setTeacher] = useState<TeacherSettings | null>(null);
  const [view, setView] = useState<View>("letters");
  const [tab, setTab] = useState<Tab>("pages");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [scan, setScan] = useState<ScanPreview | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [report, setReport] = useState<ImportReport | null>(null);
  const [teacherFor, setTeacherFor] = useState<string[] | null>(null);
  const [exchangeFor, setExchangeFor] = useState<string[] | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  const [activeModel, setActiveModel] = useState<string | null>(null);
  const [builtinModel, setBuiltinModel] = useState<string | null>(null);
  // The built-in model reads English handwriting only, so it is offered only when opted in (Settings).
  const [experimentalLocal, setExperimentalLocal] = useState(() => localStorageGet("scribe.experimentalLocal") === "1");
  const localModel = activeModel ?? (experimentalLocal ? builtinModel : null);
  const [localFor, setLocalFor] = useState<string[] | null>(null);
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<Set<string> | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const lastIndex = useRef(0);

  const refresh = () => api.library().then(setLib).catch((e) => setError(errorText(e)));
  useEffect(() => {
    api.info().then(setInfo).catch((e) => setError(errorText(e)));
    if (__GEMINI__) api.teacherSettings().then(setTeacher).catch(() => {});
    api
      .localModels()
      .then((o) => {
        setActiveModel(o.active);
        setBuiltinModel(o.builtin);
      })
      .catch(() => {});
    refresh();
    const unlisten = listen<Progress>("import-progress", (e) => setProgress(e.payload));
    return () => void unlisten.then((f) => f());
  }, []);

  const letters = lib?.letters ?? [];
  const visible = useMemo(
    () => letters.filter((l) => (filter === "all" || (filter === "review" ? !l.approved : l.approved)) && (!matches || matches.has(l.id))),
    [letters, filter, matches],
  );

  // Search letter IDs, source file names and transcript text (debounced).
  useEffect(() => {
    if (!query.trim()) return setMatches(null);
    const t = setTimeout(() => api.searchLetters(query).then((ids) => setMatches(new Set(ids))).catch((e) => setError(errorText(e))), 250);
    return () => clearTimeout(t);
  }, [query, lib]);

  async function exportLetter(id: string) {
    const path = await save({
      title: "Export transcription",
      defaultPath: `${id}.docx`,
      filters: [
        { name: "Word document", extensions: ["docx"] },
        { name: "PDF", extensions: ["pdf"] },
        { name: "Plain text", extensions: ["txt"] },
        { name: "JSON with provenance", extensions: ["json"] },
      ],
    });
    if (!path) return;
    try {
      await api.exportLetter(id, path);
      setNotice(`Exported to ${path}`);
    } catch (e) {
      setError(errorText(e));
    }
  }
  const index = letters.findIndex((l) => l.id === selectedId);
  const letter = index >= 0 ? letters[index] : null;
  if (index >= 0) lastIndex.current = index;

  useEffect(() => {
    if (lib && !letter && letters.length) setSelectedId(letters[Math.min(lastIndex.current, letters.length - 1)].id);
  }, [lib, letter, letters]);

  async function run(action: () => Promise<Library>) {
    setBusy(true);
    setError(null);
    try {
      setLib(await action());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function chooseFolder() {
    const folder = await open({ directory: true, multiple: false, title: "Choose a folder of letters" });
    if (typeof folder !== "string") return;
    setBusy(true);
    setError(null);
    try {
      setReport(null);
      setScan(await api.scanFolder(folder));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function startImport() {
    if (!scan) return;
    setProgress({ done: 0, total: scan.new_count, current: "" });
    try {
      setReport(await api.importScanned());
      await refresh();
    } catch (e) {
      setError(errorText(e));
      setScan(null);
    } finally {
      setProgress(null);
    }
  }

  const dialogOpen = !!scan || !!teacherFor || !!localFor || !!exchangeFor;
  const step = (delta: number) => {
    const at = visible.findIndex((l) => l.id === selectedId);
    const target = visible[Math.min(visible.length - 1, Math.max(0, at + delta))];
    if (target) setSelectedId(target.id);
  };
  const undo = () => lib?.undo && run(api.undo);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (view !== "letters" || dialogOpen || busy) return;
      if (e.target instanceof Element && e.target.closest("input, textarea, select")) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        undo();
      } else if (!e.ctrlKey && !e.metaKey && !e.altKey && (e.key === "ArrowDown" || e.key === "j")) {
        e.preventDefault();
        step(1);
      } else if (!e.ctrlKey && !e.metaKey && !e.altKey && (e.key === "ArrowUp" || e.key === "k")) {
        e.preventDefault();
        step(-1);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const counts = {
    all: letters.length,
    review: letters.filter((l) => !l.approved).length,
    approved: letters.filter((l) => l.approved).length,
  };
  const pendingTeacher = letters.filter((l) => l.approved && !l.transcript).map((l) => l.id);
  // Gemini and Antigravity: letters without a human reference or a cloud draft awaiting review.
  // The Antigravity dialog shows future test letters as held back (their references are typed blind).
  const needsReference = letters.filter((l) => l.approved && l.needs_reference).map((l) => l.id);

  return (
    <div className="app" aria-busy={busy}>
      <header className="topbar">
        <div className="brand">
          <span className="logo" aria-hidden>
            S
          </span>
          {__STUDIO__ ? "Scribe Studio" : "Scribe"}
        </div>
        <nav className="views" aria-label="Sections">
          {VIEWS.map((v) => (
            <button key={v} className={view === v ? "active" : ""} aria-current={view === v} onClick={() => setView(v)}>
              {v[0].toUpperCase() + v.slice(1)}
            </button>
          ))}
        </nav>
        <span className="spacer" />
        {__GEMINI__ && teacher?.enabled ? (
          <span
            className="cloud-badge"
            title={`Approved letters may be sent to Gemini${__STUDIO__ ? " or exported for Antigravity" : ""} after per-batch confirmation`}
          >
            Gemini enabled
          </span>
        ) : (
          <span className="local-badge" title="Nothing is sent over the network">
            Local only
          </span>
        )}
        {view === "letters" && (
          <>
            {localModel && pendingTeacher.length > 0 && (
              <button
                onClick={() => setLocalFor(pendingTeacher)}
                disabled={busy}
                title={activeModel ? `Offline, with ${activeModel}` : "Offline, with the built-in base model (experimental)"}
              >
                Transcribe locally ({pendingTeacher.length})
              </button>
            )}
            {__GEMINI__ && teacher?.enabled && needsReference.length > 0 && (
              <button onClick={() => setTeacherFor(needsReference)} disabled={busy} title="Approved letters without a human reference or a cloud draft awaiting review">
                Gemini batch ({needsReference.length})…
              </button>
            )}
            {__STUDIO__ && teacher?.enabled && needsReference.length > 0 && (
              <button onClick={() => setExchangeFor(needsReference)} disabled={busy} title="Dataset drafts; future test letters are held back">
                Antigravity export ({needsReference.length})…
              </button>
            )}
            <button onClick={undo} disabled={!lib?.undo || busy} title="Undo (Ctrl+Z)">
              Undo{lib?.undo ? ` ${lib.undo.replace("_", " ")}` : ""}
            </button>
            <button className="primary" onClick={chooseFolder} disabled={busy}>
              Import folder…
            </button>
          </>
        )}
      </header>

      {error && (
        <div className="error" role="alert">
          <span>{error}</span>
          <button onClick={() => setError(null)} aria-label="Dismiss error">
            ✕
          </button>
        </div>
      )}

      {notice && (
        <div className="notice" role="status">
          <span>{notice}</span>
          <button onClick={() => setNotice(null)} aria-label="Dismiss">
            ✕
          </button>
        </div>
      )}

      {view === "settings" ? (
        <main className="editor">
          <SettingsView
            dataRoot={info.data_root}
            onTeacherChange={setTeacher}
            builtinModel={builtinModel}
            experimentalLocal={experimentalLocal}
            onExperimentalLocal={(on) => {
              setExperimentalLocal(on);
              localStorageSet("scribe.experimentalLocal", on ? "1" : "0");
            }}
          >
            <StoragePanel />
            <BackupPanel user={info.user} />
          </SettingsView>
        </main>
      ) : __STUDIO__ && view === "models" ? (
        <main className="editor">
          <ModelsView user={info.user} onActiveChange={setActiveModel} />
        </main>
      ) : __STUDIO__ && view === "dataset" ? (
        <main className="editor">
          <DatasetView
            user={info.user}
            dataRoot={info.data_root}
            onChanged={() => {
              refresh();
              setReloadToken((t) => t + 1);
            }}
          />
        </main>
      ) : (
        <div className="body">
          <nav className="sidebar" aria-label="Letters">
            <input className="search" type="search" placeholder="Search text, file or ID" value={query} onChange={(e) => setQuery(e.target.value)} aria-label="Search letters" />
            <div className="filters" role="tablist">
              {(["all", "review", "approved"] as const).map((f) => (
                <button key={f} role="tab" aria-selected={filter === f} className={filter === f ? "active" : ""} onClick={() => setFilter(f)}>
                  {f === "all" ? "All" : f === "review" ? "To review" : "Approved"} <span className="count">{counts[f]}</span>
                </button>
              ))}
            </div>
            <ol className="letter-list">
              {visible.map((l) => {
                const t = l.transcript && TRANSCRIPT_BADGE[l.transcript[1]];
                return (
                  <li key={l.id}>
                    <button className={l.id === selectedId ? "letter-item selected" : "letter-item"} aria-current={l.id === selectedId} onClick={() => setSelectedId(l.id)}>
                      <span className="letter-title">Letter {letters.indexOf(l) + 1}</span>
                      <span className="letter-sub">{letterLabel(l)}</span>
                      <span className="badges">
                        {l.approved ? (
                          <span className="badge ok">Approved</span>
                        ) : l.needs_attention ? (
                          <span className="badge warn">Check boundaries</span>
                        ) : (
                          <span className="badge">Unreviewed</span>
                        )}
                        {t && <span className={t[1]}>{t[0]}</span>}
                        {l.split === "test" && (
                          <span className="badge warn" title="Held out for testing: reviewers type it without AI drafts">
                            Test
                          </span>
                        )}
                        <span className="badge plain">{l.pages.length} p.</span>
                      </span>
                    </button>
                  </li>
                );
              })}
            </ol>
          </nav>

          <main className="editor">
            {!lib ? (
              <p className="empty muted">Loading library…</p>
            ) : letters.length === 0 ? (
              <div className="empty">
                <h1>No letters yet</h1>
                <p className="muted">
                  Import a folder of PDFs or page scans. Scribe proposes where each letter begins and ends; you review and correct every proposal.
                </p>
                <button className="primary" onClick={chooseFolder}>
                  Import folder…
                </button>
              </div>
            ) : letter ? (
              <>
                <div className="letter-head">
                  <div>
                    <h1>
                      Letter {index + 1} <span className="muted">of {letters.length}</span>
                    </h1>
                    <p className="muted mono" title="Stable letter ID">
                      {letter.id} · version {letter.version}
                      {letter.split_from && <> · split from {letter.split_from}</>}
                    </p>
                  </div>
                  <span className="spacer" />
                  <button onClick={() => exportLetter(letter.id)} disabled={!letter.transcript} title={letter.transcript ? "DOCX, PDF, TXT or JSON" : "No transcript yet"}>
                    Export…
                  </button>
                  <div className="tabs" role="tablist">
                    {(["pages", "transcript"] as const).map((t) => (
                      <button key={t} role="tab" aria-selected={tab === t} className={tab === t ? "active" : ""} onClick={() => setTab(t)}>
                        {t === "pages" ? "Pages" : "Transcript"}
                      </button>
                    ))}
                  </div>
                </div>
                {tab === "pages" ? (
                  <PagesView
                    letter={letter}
                    prev={index > 0 ? letters[index - 1] : null}
                    next={index < letters.length - 1 ? letters[index + 1] : null}
                    busy={busy}
                    keysBlocked={dialogOpen}
                    run={run}
                  />
                ) : (
                  <TranscriptView
                    letter={letter}
                    user={info.user}
                    teacherEnabled={!!teacher?.enabled}
                    onOpenTeacher={() => setTeacherFor([letter.id])}
                    onLocal={localModel ? () => setLocalFor([letter.id]) : undefined}
                    onChanged={refresh}
                    reloadToken={reloadToken}
                  />
                )}
              </>
            ) : null}
          </main>
        </div>
      )}

      {view === "letters" && tab === "pages" && (
        <footer className="hints" aria-label="Keyboard shortcuts">
          <kbd>↑</kbd>
          <kbd>↓</kbd> letter · <kbd>←</kbd>
          <kbd>→</kbd> page · <kbd>S</kbd> split · <kbd>M</kbd> merge next · <kbd>[</kbd> <kbd>]</kbd> move page · <kbd>R</kbd> rotate ·{" "}
          <kbd>Enter</kbd> view/crop · <kbd>A</kbd> approve · <kbd>Ctrl</kbd>+<kbd>Z</kbd> undo · drag pages to reorder
        </footer>
      )}

      {scan && (
        <ImportDialog
          scan={scan}
          progress={progress}
          report={report}
          onImport={startImport}
          onCancelImport={() => void api.cancelImport()}
          onClose={() => {
            setScan(null);
            setReport(null);
          }}
        />
      )}
      {localFor && (
        <LocalDialog
          letters={localFor}
          model={activeModel ? null : builtinModel}
          experimental={!activeModel}
          onClose={(changed) => {
            setLocalFor(null);
            if (changed) {
              refresh();
              setReloadToken((t) => t + 1);
            }
          }}
        />
      )}
      {__STUDIO__ && exchangeFor && <ExchangeDialog letters={exchangeFor} user={info.user} onClose={() => setExchangeFor(null)} />}
      {__GEMINI__ && teacherFor && (
        <TeacherDialog
          letters={teacherFor}
          user={info.user}
          onClose={(changed) => {
            setTeacherFor(null);
            if (changed) {
              refresh();
              setReloadToken((t) => t + 1);
            }
          }}
        />
      )}
    </div>
  );
}
