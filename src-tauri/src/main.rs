// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod database;
mod editor_targets;
mod embedded_terminal;
mod platforms;
#[cfg(test)]
mod real_data_audit;
mod session_service;
mod session_transfer;
mod settings;
mod shell;
mod terminal;
mod update_checker;

use database::{DbState, PromptCreate, PromptUpdate};
use session_service::DashboardSummary;
use settings::{AppSettingsPatch, SharedSettingsState};
use tauri::Manager;
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_dialog::DialogExt;

// ─── Desktop Commands ───

#[tauri::command]
fn app_bootstrap(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedSettingsState>,
) -> Result<settings::DesktopSnapshot, String> {
    settings::bootstrap(&app, state.inner())
}

#[tauri::command]
fn app_settings_set(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedSettingsState>,
    patch: AppSettingsPatch,
) -> Result<settings::DesktopSnapshot, String> {
    settings::update_settings(&app, state.inner(), patch)
}

#[tauri::command]
fn app_show_main_window(app: tauri::AppHandle) {
    shell::show_main_window(&app);
}

#[tauri::command]
async fn check_update(app: tauri::AppHandle) -> Result<update_checker::UpdateInfo, String> {
    let version = app.config().version.clone().unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || update_checker::check_update(&version))
        .await
        .map_err(|e| format!("Task error: {e}"))?
}

#[tauri::command]
async fn dashboard_summary(
    db: tauri::State<'_, DbState>,
    settings_state: tauri::State<'_, SharedSettingsState>,
) -> Result<DashboardSummary, String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?
        .clone();
    let db_path = db.db_path.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let db = DbState::new(&db_path)?;
        session_service::dashboard_summary(&db, &settings)
    })
    .await
    .map_err(|e| format!("Task error: {e}"))?
}

#[tauri::command]
async fn session_list(
    db: tauri::State<'_, DbState>,
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    query: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
    show_archived: Option<bool>,
) -> Result<session_service::SessionListResponse, String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?
        .clone();
    let db_path = db.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = DbState::new(&db_path)?;
        session_service::session_list(
            &db,
            &settings,
            &platform,
            query.as_deref(),
            limit,
            offset.unwrap_or(0),
            show_archived.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("Task error: {e}"))?
}

#[tauri::command]
fn session_detail(
    db: tauri::State<'_, DbState>,
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    session_key: String,
) -> Result<platforms::SessionDetail, String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?;
    session_service::session_detail(&db, &settings, &platform, &session_key)
}

#[tauri::command]
async fn session_execution_output(
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    session_key: String,
    edit_target: String,
) -> Result<String, String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        session_service::session_execution_output(&settings, &platform, &session_key, &edit_target)
    })
    .await
    .map_err(|e| format!("Task error: {e}"))?
}

#[tauri::command]
async fn session_execution_outputs(
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    session_key: String,
    edit_targets: Vec<String>,
) -> Result<std::collections::HashMap<String, String>, String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        session_service::session_execution_outputs(
            &settings,
            &platform,
            &session_key,
            &edit_targets,
        )
    })
    .await
    .map_err(|e| format!("Task error: {e}"))?
}

#[tauri::command]
async fn launch_session_terminal(
    settings_state: tauri::State<'_, SharedSettingsState>,
    command: String,
    cwd: Option<String>,
) -> Result<bool, String> {
    let preferred_terminal = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?
        .preferred_terminal
        .clone();

    tauri::async_runtime::spawn_blocking(move || {
        terminal::launch_session_terminal(&command, cwd.as_deref(), preferred_terminal.as_deref())
    })
    .await
    .map_err(|e| format!("Task error: {e}"))??;

    Ok(true)
}

#[tauri::command]
fn list_editor_targets() -> Result<Vec<editor_targets::EditorTarget>, String> {
    Ok(editor_targets::list_available_editor_targets())
}

#[tauri::command]
async fn open_path_in_editor(editor_id: String, path: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        editor_targets::open_path_in_editor(&editor_id, &path)
    })
    .await
    .map_err(|e| format!("Task error: {e}"))??;

    Ok(true)
}

#[tauri::command]
fn session_set_alias(
    db: tauri::State<'_, DbState>,
    platform: String,
    session_key: String,
    title: String,
) -> Result<database::SessionAlias, String> {
    session_service::session_set_alias(&db, &platform, &session_key, &title)
}

#[tauri::command]
fn session_toggle_flag(
    db: tauri::State<'_, DbState>,
    platform: String,
    session_key: String,
    flag: String,
) -> Result<bool, String> {
    session_service::session_toggle_flag(&db, &platform, &session_key, &flag)
}

#[tauri::command]
fn session_batch_set_flag(
    db: tauri::State<'_, DbState>,
    platform: String,
    session_keys: Vec<String>,
    flag: String,
    set: bool,
) -> Result<usize, String> {
    session_service::session_batch_set_flag(&db, &platform, &session_keys, &flag, set)
}

#[tauri::command]
fn session_edit_message(
    db: tauri::State<'_, DbState>,
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    message_id: String,
    content: String,
    session_key: String,
    expected_content: Option<String>,
) -> Result<(), String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?;
    session_service::session_edit_message(
        &db,
        &settings,
        &platform,
        &message_id,
        &content,
        &session_key,
        expected_content.as_deref(),
    )
}

#[tauri::command]
fn session_erase_tool_call(
    db: tauri::State<'_, DbState>,
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    tool_call_id: String,
    session_key: String,
) -> Result<(), String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?;
    session_service::session_erase_tool_call(&db, &settings, &platform, &tool_call_id, &session_key)
}

#[tauri::command]
fn session_erase_messages(
    db: tauri::State<'_, DbState>,
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    session_key: String,
    targets: Vec<session_service::EraseTarget>,
) -> Result<session_service::BatchEraseResult, String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?;
    session_service::session_erase_messages(&db, &settings, &platform, &session_key, &targets)
}

#[tauri::command]
fn session_edit_log(
    db: tauri::State<'_, DbState>,
    platform: String,
    session_key: String,
) -> Result<Vec<database::EditLog>, String> {
    session_service::session_edit_log(&db, &platform, &session_key)
}

#[tauri::command]
fn session_delete_edit_log(
    db: tauri::State<'_, DbState>,
    platform: String,
    session_key: String,
    edit_log_id: i64,
) -> Result<bool, String> {
    session_service::session_delete_edit_log(&db, &platform, &session_key, edit_log_id)
}

#[tauri::command]
fn session_clear_edit_logs(
    db: tauri::State<'_, DbState>,
    platform: String,
    session_key: String,
) -> Result<usize, String> {
    session_service::session_clear_edit_logs(&db, &platform, &session_key)
}

#[tauri::command]
fn session_restore_message(
    db: tauri::State<'_, DbState>,
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    edit_log_id: i64,
    session_key: String,
) -> Result<(), String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?;
    session_service::session_restore_message(&db, &settings, &platform, edit_log_id, &session_key)
}

/// Ask the user where to save an export. The path never comes from the
/// webview, so page content cannot pick where files are written.
fn pick_export_path(
    app: &tauri::AppHandle,
    default_name: &str,
    filter_name: &str,
    extension: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    let file_name: String = default_name
        .chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            ch if ch.is_control() => '-',
            ch => ch,
        })
        .collect();
    let Some(picked) = app
        .dialog()
        .file()
        .set_file_name(file_name)
        .add_filter(filter_name, &[extension])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    picked
        .into_path()
        .map(Some)
        .map_err(|error| error.to_string())
}

/// Returns `None` when the user cancels the save dialog.
#[tauri::command]
async fn session_export_raw_jsonl(
    app: tauri::AppHandle,
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    session_key: String,
    default_name: String,
) -> Result<Option<session_transfer::RawJsonlExportResult>, String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?
        .clone();
    let Some(output) = pick_export_path(&app, &default_name, "Session JSONL", "jsonl")? else {
        return Ok(None);
    };
    session_transfer::export_raw_jsonl(
        &settings,
        &platform,
        &session_key,
        &output.to_string_lossy(),
    )
    .map(Some)
}

/// Returns `false` when the user cancels the save dialog.
#[tauri::command]
async fn session_export_markdown(
    app: tauri::AppHandle,
    default_name: String,
    content: String,
) -> Result<bool, String> {
    let Some(output) = pick_export_path(&app, &default_name, "Markdown", "md")? else {
        return Ok(false);
    };
    std::fs::write(&output, content)
        .map_err(|error| format!("failed to write '{}': {error}", output.display()))?;
    Ok(true)
}

#[tauri::command]
fn session_probe_jsonl_import(
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    input_path: String,
) -> Result<session_transfer::RawJsonlImportPreview, String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?;
    session_transfer::probe_jsonl_import(&settings, &platform, &input_path)
}

#[tauri::command]
fn session_import_raw_jsonl(
    settings_state: tauri::State<'_, SharedSettingsState>,
    platform: String,
    input_path: String,
    conflict_policy: session_transfer::ImportConflictPolicy,
) -> Result<session_transfer::RawJsonlImportResult, String> {
    let settings = settings_state
        .settings
        .lock()
        .map_err(|_| "lock error".to_string())?;
    session_transfer::import_raw_jsonl(&settings, &platform, &input_path, conflict_policy)
}

// ─── Prompt Commands ───

#[tauri::command]
fn prompt_list(
    db: tauri::State<'_, DbState>,
    search: Option<&str>,
    tag: Option<&str>,
) -> Result<Vec<database::Prompt>, String> {
    database::list_prompts(&db.conn, search, tag)
}

#[tauri::command]
fn prompt_create(
    db: tauri::State<'_, DbState>,
    input: PromptCreate,
) -> Result<database::Prompt, String> {
    database::create_prompt(&db.conn, &input)
}

#[tauri::command]
fn prompt_update(
    db: tauri::State<'_, DbState>,
    id: i64,
    input: PromptUpdate,
) -> Result<database::Prompt, String> {
    database::update_prompt(&db.conn, id, &input)
}

#[tauri::command]
fn prompt_delete(db: tauri::State<'_, DbState>, id: i64) -> Result<(), String> {
    database::delete_prompt(&db.conn, id)
}

#[tauri::command]
fn prompt_use(db: tauri::State<'_, DbState>, id: i64) -> Result<database::Prompt, String> {
    database::increment_prompt_use(&db.conn, id)
}

#[tauri::command]
fn prompt_export(db: tauri::State<'_, DbState>) -> Result<Vec<database::Prompt>, String> {
    database::export_prompts(&db.conn)
}

#[tauri::command]
fn prompt_import(
    db: tauri::State<'_, DbState>,
    prompts: Vec<PromptCreate>,
) -> Result<usize, String> {
    database::import_prompts(&db.conn, &prompts)
}

// ─── Main ───

fn main() {
    tauri::Builder::default()
        .manage(embedded_terminal::EmbeddedTerminalState::default())
        .manage(SharedSettingsState::default())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            shell::show_main_window(app);
        }))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        & !tauri_plugin_window_state::StateFlags::DECORATIONS,
                )
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None::<Vec<&'static str>>,
        ))
        .setup(|app| {
            #[cfg(not(target_os = "macos"))]
            if let Some(main_window) = app.get_webview_window("main") {
                let _ = main_window.set_decorations(false);
            }

            // Settings
            let state = app.state::<SharedSettingsState>();
            settings::initialize(app.handle(), state.inner())?;
            shell::sync_close_to_tray_flag(settings::close_to_tray_enabled(state.inner()));
            if let Err(error) = shell::setup_tray(app.handle()) {
                eprintln!("tray icon unavailable: {error}");
            }

            // Database
            let data_dir = settings::ensure_data_dir(app.handle())?;
            platforms::safe_write::set_backup_root(data_dir.join("session-backups"));
            let db_path = data_dir.join("memory-forge.db");
            let db_state = DbState::new(db_path.to_string_lossy().as_ref())?;
            {
                let conn = db_state.conn.lock().unwrap();
                database::init_tables(&conn)?;
            }
            app.manage(db_state);

            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window
                    .state::<embedded_terminal::EmbeddedTerminalState>()
                    .stop_all();
            }
            shell::handle_window_event(window, event);
        })
        .invoke_handler(tauri::generate_handler![
            // Desktop
            app_bootstrap,
            app_settings_set,
            app_show_main_window,
            check_update,
            dashboard_summary,
            session_list,
            session_detail,
            session_execution_output,
            session_execution_outputs,
            launch_session_terminal,
            embedded_terminal::start_embedded_terminal,
            embedded_terminal::write_embedded_terminal,
            embedded_terminal::resize_embedded_terminal,
            embedded_terminal::stop_embedded_terminal,
            list_editor_targets,
            open_path_in_editor,
            session_set_alias,
            session_toggle_flag,
            session_batch_set_flag,
            session_edit_message,
            session_erase_tool_call,
            session_erase_messages,
            session_edit_log,
            session_delete_edit_log,
            session_clear_edit_logs,
            session_restore_message,
            session_export_raw_jsonl,
            session_export_markdown,
            session_probe_jsonl_import,
            session_import_raw_jsonl,
            // Prompts
            prompt_list,
            prompt_create,
            prompt_update,
            prompt_delete,
            prompt_use,
            prompt_export,
            prompt_import,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
