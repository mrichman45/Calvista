#[allow(unused_imports)]
use crate::i18n::{t as tr, LFormat};
use serde::{Deserialize, Serialize};

/// Sign-in app credentials baked in at build time, so users only see a
/// tr("Sign in") button. Set these environment variables when running
/// `cargo build` (see oauth.env.example).
/// Calvista's own Google sign-in keys, so every build can sign in to Google.
/// (Google treats a desktop app's client secret as not confidential.)
/// CALVISTA_GOOGLE_CLIENT_ID / _SECRET at build time (oauth.env) override them.
const DEFAULT_GOOGLE_ID: &str = "230925726572-3k27964kbifeeuerkktef7o4pnofe67n.apps.googleusercontent.com";
const DEFAULT_GOOGLE_SECRET: &str = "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";

pub const BUILTIN_GOOGLE_ID: Option<&str> = match option_env!("CALVISTA_GOOGLE_CLIENT_ID") {
    Some(v) => Some(v),
    None => Some(DEFAULT_GOOGLE_ID),
};
pub const BUILTIN_GOOGLE_SECRET: Option<&str> = match option_env!("CALVISTA_GOOGLE_CLIENT_SECRET") {
    Some(v) => Some(v),
    None => Some(DEFAULT_GOOGLE_SECRET),
};
pub const BUILTIN_MS_ID: Option<&str> = option_env!("CALVISTA_MS_CLIENT_ID");

fn builtin(v: Option<&str>) -> String {
    v.map(|s| s.trim().to_string()).unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl std::fmt::Display for ThemeMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ThemeMode::System => tr("Follow system"),
            ThemeMode::Light => tr("Light"),
            ThemeMode::Dark => tr("Dark"),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FirstDay {
    #[default]
    Monday,
    Sunday,
    Saturday,
}

impl FirstDay {
    pub fn weekday(&self) -> chrono::Weekday {
        match self {
            FirstDay::Monday => chrono::Weekday::Mon,
            FirstDay::Sunday => chrono::Weekday::Sun,
            FirstDay::Saturday => chrono::Weekday::Sat,
        }
    }
}

impl std::fmt::Display for FirstDay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            FirstDay::Monday => tr("Monday"),
            FirstDay::Sunday => tr("Sunday"),
            FirstDay::Saturday => tr("Saturday"),
        })
    }
}

/// How many days the Week view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WeekSpan {
    #[default]
    Full,
    Work,
    Three,
}

impl WeekSpan {
    pub fn days(self) -> i64 {
        match self {
            WeekSpan::Full => 7,
            WeekSpan::Work => 5,
            WeekSpan::Three => 3,
        }
    }
}

impl std::fmt::Display for WeekSpan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            WeekSpan::Full => crate::i18n::t("7 days"),
            WeekSpan::Work => crate::i18n::t("Work week (Mon–Fri)"),
            WeekSpan::Three => crate::i18n::t("3 days"),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub accent: u32,
    pub text_color: Option<u32>,
    pub background: String,
    pub background_dim: f32,
    /// Header and sidebar color; None follows the window.
    #[serde(default)]
    pub menu_color: Option<u32>,
    /// Main area and dialog color; None is the light or dark default.
    #[serde(default)]
    pub window_color: Option<u32>,
    /// The ready-made theme last chosen ("" or "Custom" when changed by hand).
    #[serde(default)]
    pub preset: String,
    /// When not empty, events and calendars show only these colors.
    #[serde(default)]
    pub event_colors: Vec<u32>,
    /// A morning notification listing the day's events.
    #[serde(default)]
    pub daily_summary: bool,
    /// "HH:MM", local time.
    #[serde(default = "default_summary_time")]
    pub summary_time: String,
    /// Shade the hours outside the working day in Day and Week views.
    #[serde(default = "yes")]
    pub work_hours: bool,
    #[serde(default = "default_work_start")]
    pub work_start: u32,
    #[serde(default = "default_work_end")]
    pub work_end: u32,
    pub first_day: FirstDay,
    pub week_numbers: bool,
    #[serde(default)]
    pub week_span: WeekSpan,
    pub time_24h: bool,
    pub default_duration: i64,
    pub default_reminder: i64,
    pub default_calendar: Option<i64>,
    pub sync_minutes: u64,
    pub notifications: bool,
    pub show_declined: bool,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub ms_client_id: String,
    pub list_days: i64,
    pub sidebar: bool,
    pub view: String,
    pub notify_invites: bool,
    pub autostart: bool,
    /// Interface language code; empty = follow the system.
    pub language: String,
    // Missing in settings saved by 1.0, so it reads as false there.
    #[serde(default)]
    pub migrated_1_1: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeMode::System,
            accent: 0x1E88E5,
            text_color: None,
            background: String::new(),
            background_dim: 0.82,
            menu_color: None,
            window_color: None,
            preset: String::new(),
            event_colors: Vec::new(),
            daily_summary: false,
            summary_time: default_summary_time(),
            work_hours: true,
            work_start: default_work_start(),
            work_end: default_work_end(),
            first_day: FirstDay::Monday,
            week_numbers: true,
            week_span: WeekSpan::Full,
            time_24h: !uses_12h_locale(),
            default_duration: 60,
            default_reminder: 15,
            default_calendar: None,
            sync_minutes: 1,
            notifications: true,
            show_declined: true,
            google_client_id: String::new(),
            google_client_secret: String::new(),
            ms_client_id: String::new(),
            list_days: 60,
            sidebar: true,
            view: "month".into(),
            notify_invites: true,
            autostart: false,
            language: String::new(),
            migrated_1_1: true,
        }
    }
}

fn uses_12h_locale() -> bool {
    let lang = std::env::var("LC_TIME")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    ["en_US", "en_CA", "en_AU", "en_PH", "en_IN"]
        .iter()
        .any(|l| lang.starts_with(l))
}

impl Settings {
    pub fn google_id(&self) -> String {
        if self.google_client_id.is_empty() { builtin(BUILTIN_GOOGLE_ID) } else { self.google_client_id.clone() }
    }
    pub fn google_secret(&self) -> String {
        if self.google_client_id.is_empty() { builtin(BUILTIN_GOOGLE_SECRET) } else { self.google_client_secret.clone() }
    }
    pub fn ms_id(&self) -> String {
        if self.ms_client_id.is_empty() { builtin(BUILTIN_MS_ID) } else { self.ms_client_id.clone() }
    }
}

fn autostart_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("autostart").join("calvista.desktop"))
}

/// Left behind when the user turns "Start at login" off, so the installer
/// doesn't turn it back on.
fn autostart_off_marker() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("calvista").join("autostart-off"))
}

/// Whether Calvista is in the desktop's start-at-login list right now.
pub fn autostart_enabled() -> bool {
    autostart_path().map(|p| p.exists()).unwrap_or(false)
}

/// The installed program, not a copy run from a download folder or one
/// replaced by an update (Linux then reports the old path with " (deleted)").
fn installed_exe() -> String {
    let home = dirs::home_dir().unwrap_or_default();
    for p in [home.join(".local/bin/calvista"), std::path::PathBuf::from("/usr/bin/calvista")] {
        if p.exists() {
            return p.to_string_lossy().to_string();
        }
    }
    std::env::current_exe()
        .map(|e| e.to_string_lossy().trim_end_matches(" (deleted)").to_string())
        .unwrap_or_else(|_| "calvista".into())
}

/// Adds or removes Calvista from the desktop's "start at login" list.
pub fn set_autostart(on: bool) -> std::io::Result<()> {
    let Some(p) = autostart_path() else { return Ok(()) };
    if let Some(m) = autostart_off_marker() {
        if on {
            let _ = std::fs::remove_file(&m);
        } else if let Some(dir) = m.parent() {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(&m, "Start at login was turned off in Calvista's settings.\n");
        }
    }
    if on {
        std::fs::create_dir_all(p.parent().unwrap())?;
        let exe = installed_exe();
        std::fs::write(
            &p,
            format!(
                "[Desktop Entry]\nType=Application\nName=Calvista\nComment=Calendar\nExec={exe} --hidden\nIcon=calvista\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
            ),
        )
    } else {
        match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

fn default_summary_time() -> String {
    "07:30".into()
}
fn yes() -> bool {
    true
}
fn default_work_start() -> u32 {
    8
}
fn default_work_end() -> u32 {
    17
}

#[cfg(test)]
mod autostart_tests {
    use super::*;
    #[test]
    fn toggle_and_installer_marker() {
        let dir = std::env::temp_dir().join(format!("cv-autostart-{}", std::process::id()));
        // Only this test reads the config folder, so changing it here is safe.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir) };
        set_autostart(true).unwrap();
        assert!(autostart_enabled());
        let entry = std::fs::read_to_string(dir.join("autostart/calvista.desktop")).unwrap();
        assert!(entry.contains("--hidden") && !entry.contains("(deleted)"));
        assert!(!dir.join("calvista/autostart-off").exists());
        set_autostart(false).unwrap();
        assert!(!autostart_enabled());
        assert!(dir.join("calvista/autostart-off").exists(), "tells the installer to leave it off");
        set_autostart(true).unwrap();
        assert!(autostart_enabled() && !dir.join("calvista/autostart-off").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
