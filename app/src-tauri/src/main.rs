#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use scribe_core::ingest::{self, ImportReport, ScanPreview, ScanStatus, Skipped};
use scribe_core::library::{self, Library};
use scribe_core::render::{self, Crop};
use scribe_core::{edit, Store};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::http::{Response, StatusCode, Uri};
use tauri::{AppHandle, Emitter, Manager, State};

mod model_cmds;
mod review;
/// Gemini transcription: the working engine until a trained model passes evaluation (owner
/// clarification, 2026-11-30). In Studio and, until Phase 5, in the production build.
#[cfg(feature = "gemini")]
mod gemini_cmds;
/// Pre-production tools (directive Amendment 1): not compiled into the production build.
#[cfg(feature = "studio")]
mod studio_cmds;

struct AppState {
    store: Mutex<Store>,
    last_scan: Mutex<Option<ScanPreview>>,
    cancel_import: AtomicBool,
    #[cfg(feature = "gemini")]
    cancel_teacher: AtomicBool,
    cancel_local: AtomicBool,
    /// Loaded local model, kept between batches.
    student: Mutex<Option<scribe_core::infer::Student>>,
    /// The running training process, if any.
    #[cfg(feature = "studio")]
    training: Mutex<Option<(i64, std::process::Child)>>,
}

type Cmd<T> = Result<T, String>;

fn with_store<T>(state: &AppState, f: impl FnOnce(&mut Store) -> scribe_core::Result<T>) -> Cmd<T> {
    let mut store = state.store.lock().map_err(|_| "storage lock poisoned; restart Scribe".to_string())?;
    f(&mut store).map_err(|e| e.to_string())
}

/// Every edit returns the refreshed library so the UI never shows stale state.
fn edit_then_library(state: &AppState, f: impl FnOnce(&mut Store) -> scribe_core::Result<()>) -> Cmd<Library> {
    with_store(state, |s| {
        f(s)?;
        library::library(s)
    })
}

#[derive(serde::Serialize)]
struct Info {
    data_root: String,
    /// Default reviewer name (the Windows account name).
    user: String,
}

#[tauri::command(async)]
fn info(state: State<AppState>) -> Cmd<Info> {
    let user = std::env::var("USERNAME").unwrap_or_default();
    with_store(&state, |s| Ok(Info { data_root: s.root().display().to_string(), user }))
}

#[tauri::command(async)]
fn get_library(state: State<AppState>) -> Cmd<Library> {
    with_store(&state, |s| library::library(s))
}

/// Read-only preview. Import later accepts only files from the latest preview.
#[tauri::command(async)]
fn scan_folder(state: State<AppState>, folder: String) -> Cmd<ScanPreview> {
    let preview = with_store(&state, |s| ingest::scan_folder(s, Path::new(&folder)))?;
    *state.last_scan.lock().map_err(|_| "scan lock poisoned")? = Some(preview.clone());
    Ok(preview)
}

#[derive(Clone, serde::Serialize)]
struct Progress {
    done: usize,
    total: usize,
    current: String,
}

#[tauri::command(async)]
fn import_scanned(app: AppHandle, state: State<AppState>) -> Cmd<ImportReport> {
    let preview = state
        .last_scan
        .lock()
        .map_err(|_| "scan lock poisoned")?
        .take()
        .ok_or("scan a folder before importing")?;
    let files: Vec<&ingest::ScanFile> = preview.files.iter().filter(|f| f.status == ScanStatus::New).collect();
    state.cancel_import.store(false, Ordering::SeqCst);
    let batch = with_store(&state, |s| ingest::begin_batch(s, Path::new(&preview.folder)))?;
    let mut report = ImportReport::default();
    for (done, file) in files.iter().enumerate() {
        if state.cancel_import.load(Ordering::SeqCst) {
            report.skipped.extend(files[done..].iter().map(|f| Skipped { name: f.name.clone(), reason: "cancelled".into() }));
            break;
        }
        let _ = app.emit("import-progress", Progress { done, total: files.len(), current: file.name.clone() });
        // Lock per file: each file is its own transaction, so thumbnails and edits can interleave.
        match with_store(&state, |s| ingest::import_file(s, batch, &PathBuf::from(&file.path))) {
            Ok(source) => report.imported.push(source),
            Err(reason) => report.skipped.push(Skipped { name: file.name.clone(), reason }),
        }
    }
    let _ = app.emit("import-progress", Progress { done: files.len(), total: files.len(), current: String::new() });
    Ok(report)
}

/// Stops after the file currently being imported; completed files stay imported.
#[tauri::command(async)]
fn cancel_import(state: State<AppState>) {
    state.cancel_import.store(true, Ordering::SeqCst);
}

#[tauri::command(async)]
fn split(state: State<AppState>, letter: String, at: usize) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::split(s, &letter, at).map(|_| ()))
}

#[tauri::command(async)]
fn merge(state: State<AppState>, letters: Vec<String>) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::merge(s, &letters))
}

#[tauri::command(async)]
fn move_pages(state: State<AppState>, from: String, pages: Vec<String>, to: String, index: usize) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::move_pages(s, &from, &pages, &to, index))
}

#[tauri::command(async)]
fn reorder(state: State<AppState>, letter: String, order: Vec<String>) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::reorder(s, &letter, &order))
}

#[tauri::command(async)]
fn rotate(state: State<AppState>, letter: String, page: String, rotation: u16) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::set_rotation(s, &letter, &page, rotation))
}

#[tauri::command(async)]
fn crop(state: State<AppState>, letter: String, page: String, crop: Option<Crop>) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::set_crop(s, &letter, &page, crop))
}

/// Measures and corrects the tilt of the given pages (all when omitted) in one undoable edit.
#[tauri::command(async)]
fn straighten(state: State<AppState>, letter: String, pages: Option<Vec<String>>) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::straighten(s, &letter, pages.as_deref()).map(|_| ()))
}

#[tauri::command(async)]
fn set_skew(state: State<AppState>, letter: String, page: String, degrees: f32) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::set_skew(s, &letter, &page, degrees))
}

#[tauri::command(async)]
fn approve(state: State<AppState>, letter: String, approved: bool) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::set_approval(s, &letter, approved))
}

#[tauri::command(async)]
fn undo(state: State<AppState>) -> Cmd<Library> {
    edit_then_library(&state, |s| edit::undo(s).map(|_| ()))
}

/// `scribe://localhost/page/<page id>?w=<width>&rot=<deg>&crop=x0,y0,x1,y1`
/// Only page IDs known to the database are served; no file paths cross this boundary.
fn render_from_uri(app: &AppHandle, uri: &Uri) -> Result<Vec<u8>, String> {
    let page_id = uri.path().strip_prefix("/page/").ok_or("unknown resource")?;
    let (mut width, mut rotation, mut skew, mut crop, mut profile) = (400u32, 0u16, 0f32, None, Vec::new());
    for pair in uri.query().unwrap_or("").split('&').filter(|s| !s.is_empty()) {
        let (key, value) = pair.split_once('=').ok_or("malformed query")?;
        match key {
            "w" => width = value.parse().map_err(|_| "bad width")?,
            "rot" => rotation = value.parse().map_err(|_| "bad rotation")?,
            "skew" => skew = value.parse().map_err(|_| "bad skew")?,
            "prof" => {
                for point in value.split(',').filter(|p| !p.is_empty()) {
                    let (y, a) = point.split_once(':').ok_or("bad profile")?;
                    let (y, a): (f32, f32) = (y.parse().map_err(|_| "bad profile")?, a.parse().map_err(|_| "bad profile")?);
                    if !(0.0..=1.0).contains(&y) || a.abs() > scribe_core::deskew::MAX_ANGLE || profile.len() >= 16 {
                        return Err("bad profile".into());
                    }
                    profile.push([y, a]);
                }
            }
            "crop" => {
                let v: Vec<f32> = value.split(',').map(str::parse).collect::<Result<_, _>>().map_err(|_| "bad crop")?;
                let [x0, y0, x1, y1] = v[..] else { return Err("crop needs four numbers".into()) };
                let c = Crop { x0, y0, x1, y1 };
                c.validate().map_err(|e| e.to_string())?;
                crop = Some(c);
            }
            _ => {}
        }
    }
    if ![0, 90, 180, 270].contains(&rotation) || !skew.is_finite() || skew.abs() > scribe_core::deskew::MAX_ANGLE {
        return Err("bad rotation".into());
    }
    let state = app.state::<AppState>();
    let (loc, cache) = with_store(&state, |s| Ok((s.page_location(page_id)?, s.cache_dir())))?;
    let img = render::cached_page(&cache, page_id, &loc, width).map_err(|e| e.to_string())?;
    render::encode_jpeg(&render::apply_transform(img, rotation, skew, crop, &profile)).map_err(|e| e.to_string())
}

fn page_response(app: &AppHandle, uri: &Uri) -> Response<Vec<u8>> {
    let built = match render_from_uri(app, uri) {
        // Pixels for a page ID never change, so the URL is safe to cache.
        Ok(jpeg) => Response::builder()
            .header("Content-Type", "image/jpeg")
            .header("Cache-Control", "max-age=31536000, immutable")
            .body(jpeg),
        Err(msg) => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header("Content-Type", "text/plain")
            .body(msg.into_bytes()),
    };
    built.unwrap_or_else(|_| Response::new(Vec::new()))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let root = Store::default_root();
            let opened = Store::open(&root);
            #[cfg(feature = "studio")]
            let opened = opened.and_then(|s| scribe_core::training::recover(&s).map(|_| s));
            let store = match opened {
                Ok(s) => s,
                Err(e) => {
                    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
                    app.dialog()
                        .message(format!(
                            "Scribe cannot open its data folder
{}

{e}

Nothing was changed. Check that the folder exists and is accessible, or set SCRIBE_DATA to another folder.",
                            root.display()
                        ))
                        .title("Scribe")
                        .kind(MessageDialogKind::Error)
                        .show(|_| std::process::exit(1));
                    return Ok(());
                }
            };
            app.manage(AppState {
                store: Mutex::new(store),
                last_scan: Mutex::new(None),
                cancel_import: AtomicBool::new(false),
                #[cfg(feature = "gemini")]
                cancel_teacher: AtomicBool::new(false),
                cancel_local: AtomicBool::new(false),
                student: Mutex::new(None),
                #[cfg(feature = "studio")]
                training: Mutex::new(None),
            });
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("scribe", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || responder.respond(page_response(&app, request.uri())));
        })
        .invoke_handler(tauri::generate_handler![
            info,
            get_library,
            scan_folder,
            import_scanned,
            cancel_import,
            split,
            merge,
            move_pages,
            reorder,
            rotate,
            crop,
            straighten,
            set_skew,
            approve,
            undo,
            review::letter_transcripts,
            review::review_transcript,
            review::line_layout,
            review::detect_lines,
            review::save_line_layout,
            review::manual_transcript,
            model_cmds::local_models,
            model_cmds::local_transcribe,
            model_cmds::cancel_local,
            model_cmds::storage_usage,
            model_cmds::clear_cache,
            model_cmds::export_letter,
            model_cmds::export_library_csv,
            model_cmds::search_letters,
            model_cmds::create_backup,
            model_cmds::verify_backup,
            model_cmds::restore_backup,
            #[cfg(feature = "gemini")]
            gemini_cmds::teacher_settings,
            #[cfg(feature = "gemini")]
            gemini_cmds::save_teacher_settings,
            #[cfg(feature = "gemini")]
            gemini_cmds::save_api_key,
            #[cfg(feature = "gemini")]
            gemini_cmds::teacher_estimate,
            #[cfg(feature = "gemini")]
            gemini_cmds::teacher_run,
            #[cfg(feature = "gemini")]
            gemini_cmds::cancel_teacher,
            #[cfg(feature = "gemini")]
            gemini_cmds::check_teacher_connection,
            #[cfg(feature = "studio")]
            studio_cmds::exchange_estimate,
            #[cfg(feature = "studio")]
            studio_cmds::exchange_export,
            #[cfg(feature = "studio")]
            studio_cmds::exchange_import,
            #[cfg(feature = "studio")]
            studio_cmds::letter_meta,
            #[cfg(feature = "studio")]
            studio_cmds::save_letter_meta,
            #[cfg(feature = "studio")]
            studio_cmds::dataset_status,
            #[cfg(feature = "studio")]
            studio_cmds::create_snapshot,
            #[cfg(feature = "studio")]
            studio_cmds::models_overview,
            #[cfg(feature = "studio")]
            studio_cmds::register_model,
            #[cfg(feature = "studio")]
            studio_cmds::save_graduation_config,
            #[cfg(feature = "studio")]
            studio_cmds::graduate_model,
            #[cfg(feature = "studio")]
            studio_cmds::approve_model,
            #[cfg(feature = "studio")]
            studio_cmds::reject_model,
            #[cfg(feature = "studio")]
            studio_cmds::rollback_model,
            #[cfg(feature = "studio")]
            studio_cmds::test_letter_ids,
            #[cfg(feature = "studio")]
            studio_cmds::training_runs,
            #[cfg(feature = "studio")]
            studio_cmds::start_training,
            #[cfg(feature = "studio")]
            studio_cmds::cancel_training,
            #[cfg(feature = "studio")]
            studio_cmds::export_training_run
        ])
        .run(tauri::generate_context!())
        .expect("Scribe failed to start");
}
