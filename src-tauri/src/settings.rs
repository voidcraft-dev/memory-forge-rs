use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::window::Color;
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;

use crate::shell;

const APP_NAME: &str = "Memory Forge";
const SETTINGS_FILE_NAME: &str = "settings.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: String,
    pub locale: String,
    pub close_to_tray_on_close: bool,
    pub launch_on_startup: bool,
    pub reduce_motion: bool,
    #[serde(default = "default_hide_empty_sessions")]
    pub hide_empty_sessions: bool,
    #[serde(default)]
    pub claude_home: Option<String>,
    #[serde(default)]
    pub codex_home: Option<String>,
    #[serde(default)]
    pub codex_project_root: Option<String>,
    #[serde(default)]
    pub cursor_home: Option<String>,
    #[serde(default)]
    pub opencode_path: Option<String>,
    #[serde(default)]
    pub kiro_home: Option<String>,
    #[serde(default)]
    pub kiro_ide_home: Option<String>,
    #[serde(default)]
    pub gemini_home: Option<String>,
    #[serde(default)]
    pub grok_home: Option<String>,
    #[serde(default)]
    pub pi_home: Option<String>,
    #[serde(default)]
    pub zcode_home: Option<String>,
    #[serde(default)]
    pub workbuddy_home: Option<String>,
    #[serde(default)]
    pub cindy_home: Option<String>,
    #[serde(default)]
    pub cindy_global_home: Option<String>,
    #[serde(default)]
    pub zed_home: Option<String>,
    #[serde(default)]
    pub dsh_home: Option<String>,
    #[serde(default)]
    pub qoder_cn_home: Option<String>,
    #[serde(default)]
    pub qwen_home: Option<String>,
    #[serde(default)]
    pub cline_home: Option<String>,
    #[serde(default)]
    pub antigravity_home: Option<String>,
    #[serde(default)]
    pub codebuddy_home: Option<String>,
    #[serde(default)]
    pub devin_home: Option<String>,
    #[serde(default)]
    pub preferred_terminal: Option<String>,
    #[serde(default = "default_visible_platforms")]
    pub visible_platforms: Vec<String>,
    #[serde(default)]
    pub navigation_items: Option<Vec<String>>,
}

fn default_hide_empty_sessions() -> bool {
    true
}

fn default_visible_platforms() -> Vec<String> {
    vec![
        "claude".to_string(),
        "codex".to_string(),
        "opencode".to_string(),
        "grok".to_string(),
        "pi".to_string(),
        "cursor".to_string(),
        "kiro".to_string(),
        "kiro-ide".to_string(),
        "gemini".to_string(),
        "zcode".to_string(),
        "workbuddy".to_string(),
        "cindy".to_string(),
        "cindy-global".to_string(),
        "zed".to_string(),
        "dsh".to_string(),
        "qoder-cn".to_string(),
        "qwen".to_string(),
        "cline".to_string(),
        "antigravity".to_string(),
        "codebuddy".to_string(),
        "devin".to_string(),
    ]
}

fn default_navigation_items(visible_platforms: &[String]) -> Vec<String> {
    let mut items = visible_platforms.to_vec();
    if !items.iter().any(|item| item == "terminal-sessions") {
        let insert_at = items
            .iter()
            .position(|item| item == "codex")
            .map(|index| index + 1)
            .unwrap_or(items.len());
        items.insert(insert_at, "terminal-sessions".to_string());
    }
    items
}

fn migrate_settings(mut settings: AppSettings) -> AppSettings {
    let legacy_default_without_cursor = vec![
        "claude".to_string(),
        "codex".to_string(),
        "opencode".to_string(),
    ];
    let legacy_default_with_cursor = vec![
        "claude".to_string(),
        "codex".to_string(),
        "cursor".to_string(),
        "opencode".to_string(),
    ];
    let legacy_default_with_pi = vec![
        "claude".to_string(),
        "codex".to_string(),
        "opencode".to_string(),
        "pi".to_string(),
    ];
    let legacy_default_with_grok_after_pi = vec![
        "claude".to_string(),
        "codex".to_string(),
        "opencode".to_string(),
        "pi".to_string(),
        "grok".to_string(),
    ];

    if settings.visible_platforms == legacy_default_without_cursor
        || settings.visible_platforms == legacy_default_with_cursor
        || settings.visible_platforms == legacy_default_with_pi
        || settings.visible_platforms == legacy_default_with_grok_after_pi
    {
        settings.visible_platforms = default_visible_platforms();
    }

    if settings.navigation_items.is_none() {
        settings.navigation_items = Some(default_navigation_items(&settings.visible_platforms));
    }

    settings
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "chrono".to_string(),
            locale: "zh-CN".to_string(),
            close_to_tray_on_close: true,
            launch_on_startup: false,
            reduce_motion: false,
            hide_empty_sessions: default_hide_empty_sessions(),
            claude_home: None,
            codex_home: None,
            codex_project_root: None,
            cursor_home: None,
            opencode_path: None,
            kiro_home: None,
            kiro_ide_home: None,
            gemini_home: None,
            grok_home: None,
            pi_home: None,
            zcode_home: None,
            workbuddy_home: None,
            cindy_home: None,
            cindy_global_home: None,
            zed_home: None,
            dsh_home: None,
            qoder_cn_home: None,
            qwen_home: None,
            cline_home: None,
            antigravity_home: None,
            codebuddy_home: None,
            devin_home: None,
            preferred_terminal: None,
            visible_platforms: default_visible_platforms(),
            navigation_items: Some(default_navigation_items(&default_visible_platforms())),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsPatch {
    pub theme: Option<String>,
    pub locale: Option<String>,
    pub close_to_tray_on_close: Option<bool>,
    pub launch_on_startup: Option<bool>,
    pub reduce_motion: Option<bool>,
    pub hide_empty_sessions: Option<bool>,
    pub claude_home: Option<Option<String>>,
    pub codex_home: Option<Option<String>>,
    pub codex_project_root: Option<Option<String>>,
    pub cursor_home: Option<Option<String>>,
    pub opencode_path: Option<Option<String>>,
    pub kiro_home: Option<Option<String>>,
    pub kiro_ide_home: Option<Option<String>>,
    pub gemini_home: Option<Option<String>>,
    pub grok_home: Option<Option<String>>,
    pub pi_home: Option<Option<String>>,
    pub zcode_home: Option<Option<String>>,
    pub workbuddy_home: Option<Option<String>>,
    pub cindy_home: Option<Option<String>>,
    pub cindy_global_home: Option<Option<String>>,
    pub zed_home: Option<Option<String>>,
    pub dsh_home: Option<Option<String>>,
    pub qoder_cn_home: Option<Option<String>>,
    pub qwen_home: Option<Option<String>>,
    pub cline_home: Option<Option<String>>,
    pub antigravity_home: Option<Option<String>>,
    pub codebuddy_home: Option<Option<String>>,
    pub devin_home: Option<Option<String>>,
    pub preferred_terminal: Option<Option<String>>,
    pub visible_platforms: Option<Vec<String>>,
    pub navigation_items: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSnapshot {
    pub app_name: String,
    pub version: String,
    pub runtime: String,
    pub config_dir: String,
    pub config_file: String,
    pub data_dir: String,
    pub db_path: String,
    pub tray_available: bool,
    pub autostart_supported: bool,
    pub backup_write_platforms: Vec<String>,
    pub settings: AppSettings,
}

#[derive(Default)]
pub struct SharedSettingsState {
    pub settings: Mutex<AppSettings>,
}

pub fn initialize(app: &AppHandle, state: &SharedSettingsState) -> Result<(), String> {
    let loaded = load_settings(app)?;
    let mut guard = state
        .settings
        .lock()
        .map_err(|_| "failed to lock settings state".to_string())?;
    *guard = loaded;
    let theme = guard.theme.clone();
    drop(guard);
    apply_window_background(app, &theme);
    Ok(())
}

pub fn apply_window_background(app: &AppHandle, theme: &str) {
    let color = if matches!(theme, "braun" | "porcelain" | "linen") {
        Color(253, 253, 250, 255)
    } else {
        Color(20, 22, 26, 255)
    };
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_background_color(Some(color));
    }
}

pub fn close_to_tray_enabled(state: &SharedSettingsState) -> bool {
    state
        .settings
        .lock()
        .map(|settings| settings.close_to_tray_on_close)
        .unwrap_or(true)
}

pub fn bootstrap(app: &AppHandle, state: &SharedSettingsState) -> Result<DesktopSnapshot, String> {
    let mut settings = state
        .settings
        .lock()
        .map_err(|_| "failed to lock settings state".to_string())?;

    let autostart_supported = match app.autolaunch().is_enabled() {
        Ok(enabled) => {
            settings.launch_on_startup = enabled;
            true
        }
        Err(_) => false,
    };

    persist_settings(app, &settings)?;

    let db_path = ensure_data_dir(app)?.join("memory-forge.db");

    snapshot_from_settings(
        app,
        settings.clone(),
        autostart_supported,
        db_path.to_string_lossy().to_string(),
    )
}

pub fn update_settings(
    app: &AppHandle,
    state: &SharedSettingsState,
    patch: AppSettingsPatch,
) -> Result<DesktopSnapshot, String> {
    let mut settings = state
        .settings
        .lock()
        .map_err(|_| "failed to lock settings state".to_string())?;

    if let Some(theme) = patch.theme {
        apply_window_background(app, &theme);
        settings.theme = theme;
    }

    if let Some(locale) = patch.locale {
        settings.locale = locale;
    }

    if let Some(close_to_tray) = patch.close_to_tray_on_close {
        settings.close_to_tray_on_close = close_to_tray;
        shell::sync_close_to_tray_flag(close_to_tray);
    }

    if let Some(reduce_motion) = patch.reduce_motion {
        settings.reduce_motion = reduce_motion;
    }

    if let Some(hide_empty_sessions) = patch.hide_empty_sessions {
        settings.hide_empty_sessions = hide_empty_sessions;
    }

    if let Some(claude_home) = patch.claude_home {
        settings.claude_home = claude_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(codex_home) = patch.codex_home {
        settings.codex_home = codex_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(codex_project_root) = patch.codex_project_root {
        settings.codex_project_root = codex_project_root.filter(|s| !s.trim().is_empty());
    }

    if let Some(cursor_home) = patch.cursor_home {
        settings.cursor_home = cursor_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(opencode_path) = patch.opencode_path {
        settings.opencode_path = opencode_path.filter(|s| !s.trim().is_empty());
    }

    if let Some(kiro_home) = patch.kiro_home {
        settings.kiro_home = kiro_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(kiro_ide_home) = patch.kiro_ide_home {
        settings.kiro_ide_home = kiro_ide_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(gemini_home) = patch.gemini_home {
        settings.gemini_home = gemini_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(grok_home) = patch.grok_home {
        settings.grok_home = grok_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(pi_home) = patch.pi_home {
        settings.pi_home = pi_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(zcode_home) = patch.zcode_home {
        settings.zcode_home = zcode_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(workbuddy_home) = patch.workbuddy_home {
        settings.workbuddy_home = workbuddy_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(cindy_home) = patch.cindy_home {
        settings.cindy_home = cindy_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(cindy_global_home) = patch.cindy_global_home {
        settings.cindy_global_home = cindy_global_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(zed_home) = patch.zed_home {
        settings.zed_home = zed_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(dsh_home) = patch.dsh_home {
        settings.dsh_home = dsh_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(qoder_cn_home) = patch.qoder_cn_home {
        settings.qoder_cn_home = qoder_cn_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(qwen_home) = patch.qwen_home {
        settings.qwen_home = qwen_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(cline_home) = patch.cline_home {
        settings.cline_home = cline_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(antigravity_home) = patch.antigravity_home {
        settings.antigravity_home = antigravity_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(codebuddy_home) = patch.codebuddy_home {
        settings.codebuddy_home = codebuddy_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(devin_home) = patch.devin_home {
        settings.devin_home = devin_home.filter(|s| !s.trim().is_empty());
    }

    if let Some(preferred_terminal) = patch.preferred_terminal {
        settings.preferred_terminal = preferred_terminal.filter(|s| !s.trim().is_empty());
    }

    if let Some(visible_platforms) = patch.visible_platforms {
        settings.visible_platforms = visible_platforms;
    }

    if let Some(navigation_items) = patch.navigation_items {
        settings.navigation_items = Some(navigation_items);
    }

    let autostart_supported = if let Some(launch_on_startup) = patch.launch_on_startup {
        set_autostart(app, launch_on_startup)?;
        settings.launch_on_startup = launch_on_startup;
        true
    } else {
        match app.autolaunch().is_enabled() {
            Ok(enabled) => {
                settings.launch_on_startup = enabled;
                true
            }
            Err(_) => false,
        }
    };

    persist_settings(app, &settings)?;

    let db_path = ensure_data_dir(app)?.join("memory-forge.db");
    snapshot_from_settings(
        app,
        settings.clone(),
        autostart_supported,
        db_path.to_string_lossy().to_string(),
    )
}

fn set_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let manager = app.autolaunch();
    if enabled {
        manager
            .enable()
            .map_err(|error| format!("failed to enable autostart: {error}"))?;
        return Ok(());
    }

    match manager.disable() {
        Ok(_) => Ok(()),
        Err(error) => {
            let message = error.to_string();
            if message.contains("os error 2") {
                Ok(())
            } else {
                Err(format!("failed to disable autostart: {error}"))
            }
        }
    }
}

fn snapshot_from_settings(
    app: &AppHandle,
    settings: AppSettings,
    autostart_supported: bool,
    db_path: String,
) -> Result<DesktopSnapshot, String> {
    let config_dir = ensure_config_dir(app)?;
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("failed to resolve app data directory: {error}"))?;

    Ok(DesktopSnapshot {
        app_name: APP_NAME.to_string(),
        version: app.package_info().version.to_string(),
        runtime: "tauri".to_string(),
        config_dir: config_dir.display().to_string(),
        config_file: config_dir.join(SETTINGS_FILE_NAME).display().to_string(),
        data_dir: data_dir.display().to_string(),
        db_path,
        tray_available: shell::tray_available(),
        autostart_supported,
        backup_write_platforms: crate::platforms::BACKUP_WRITE_PLATFORMS
            .iter()
            .map(|platform| platform.to_string())
            .collect(),
        settings,
    })
}

fn load_settings(app: &AppHandle) -> Result<AppSettings, String> {
    let path = settings_file_path(app)?;
    if !path.exists() {
        let defaults = AppSettings::default();
        persist_settings(app, &defaults)?;
        return Ok(defaults);
    }

    let raw = fs::read_to_string(&path)
        .map_err(|error| format!("failed to read settings file '{}': {error}", path.display()))?;

    serde_json::from_str::<AppSettings>(&raw)
        .map(migrate_settings)
        .map_err(|error| {
            format!(
                "failed to parse settings file '{}': {error}",
                path.display()
            )
        })
}

fn persist_settings(app: &AppHandle, settings: &AppSettings) -> Result<(), String> {
    let path = settings_file_path(app)?;
    let json = serde_json::to_string_pretty(settings)
        .map_err(|error| format!("failed to serialize settings: {error}"))?;
    fs::write(&path, json).map_err(|error| {
        format!(
            "failed to write settings file '{}': {error}",
            path.display()
        )
    })
}

fn settings_file_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(ensure_config_dir(app)?.join(SETTINGS_FILE_NAME))
}

fn ensure_config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("failed to resolve config directory: {error}"))?;
    fs::create_dir_all(&config_dir).map_err(|error| {
        format!(
            "failed to create config directory '{}': {error}",
            config_dir.display()
        )
    })?;
    Ok(config_dir)
}

pub fn ensure_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("failed to resolve data directory: {error}"))?;
    fs::create_dir_all(&data_dir).map_err(|error| {
        format!(
            "failed to create data directory '{}': {error}",
            data_dir.display()
        )
    })?;
    Ok(data_dir)
}
