use crate::model::*;
#[allow(unused_imports)]
use crate::i18n::{t as tr, LFormat};
use crate::recur::{occurrences, ColorCtx};
use crate::settings::{FirstDay, Settings, ThemeMode};
use crate::store::Store;
use crate::sync;
use crate::ui::editor::{CalChoice, EdMsg, Editor, Reminder, TimeOpt};
use crate::ui::{dialogs, style, views};
use chrono::{DateTime, Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};
use iced::widget::{column, container, image, mouse_area, opaque, row, scrollable, stack, text_input, Space};
use iced::{keyboard, Element, Fill, Subscription, Task, Theme};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Day,
    Week,
    Month,
    Year,
    List,
    Tasks,
    Notes,
}

impl ViewMode {
    fn key(&self) -> &'static str {
        match self {
            ViewMode::Day => "day",
            ViewMode::Week => "week",
            ViewMode::Month => "month",
            ViewMode::Year => "year",
            ViewMode::List => "list",
            ViewMode::Tasks => "tasks",
            ViewMode::Notes => "notes",
        }
    }
    fn from_key(s: &str) -> Self {
        match s {
            "day" => ViewMode::Day,
            "week" => ViewMode::Week,
            "year" => ViewMode::Year,
            "list" => ViewMode::List,
            "tasks" => ViewMode::Tasks,
            "notes" => ViewMode::Notes,
            _ => ViewMode::Month,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    One,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    Edit,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTarget {
    Calendar(i64),
    Editor,
    Accent,
    TextColor,
    MenuColor,
    WindowColor,
    AddEventColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareKind {
    Copy,
    WhatsApp,
    Email,
    Ics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
    Accounts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Google,
    Microsoft,
    ICloud,
    Yahoo,
    Gmx,
    Nextcloud,
    OwnCloud,
    Synology,
    MailboxOrg,
    Fastmail,
    CalDav,
    Exchange,
    Holidays,
    Subscription,
    Local,
}

/// A public holiday calendar published by Google (no account needed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolidayRegion {
    pub name: &'static str,
    pub id: &'static str,
}

impl std::fmt::Display for HolidayRegion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

pub const HOLIDAY_REGIONS: &[HolidayRegion] = &[
    HolidayRegion { name: "United States", id: "en.usa" },
    HolidayRegion { name: "Canada", id: "en.canadian" },
    HolidayRegion { name: "United Kingdom", id: "en.uk" },
    HolidayRegion { name: "Ireland", id: "en.irish" },
    HolidayRegion { name: "Australia", id: "en.australian" },
    HolidayRegion { name: "New Zealand", id: "en.new_zealand" },
    HolidayRegion { name: "India", id: "en.indian" },
    HolidayRegion { name: "Mexico", id: "en.mexican" },
    HolidayRegion { name: "Brazil", id: "en.brazilian" },
    HolidayRegion { name: "Germany", id: "en.german" },
    HolidayRegion { name: "France", id: "en.french" },
    HolidayRegion { name: "Italy", id: "en.italian" },
    HolidayRegion { name: "Spain", id: "en.spain" },
    HolidayRegion { name: "Netherlands", id: "en.dutch" },
    HolidayRegion { name: "Portugal", id: "en.portuguese" },
    HolidayRegion { name: "Philippines", id: "en.philippines" },
    HolidayRegion { name: "China", id: "en.china" },
    HolidayRegion { name: "Japan", id: "en.japanese" },
    HolidayRegion { name: "South Korea", id: "en.south_korea" },
    HolidayRegion { name: "Christian holidays", id: "en.christian" },
    HolidayRegion { name: "Jewish holidays", id: "en.judaism" },
    HolidayRegion { name: "Muslim holidays", id: "en.islamic" },
    HolidayRegion { name: "Hindu holidays", id: "en.hinduism" },
];

pub fn holiday_url(id: &str) -> String {
    let cal = format!("{id}#holiday@group.v.calendar.google.com");
    let enc: String = url::form_urlencoded::byte_serialize(cal.as_bytes()).collect();
    format!("https://calendar.google.com/calendar/ical/{enc}/public/basic.ics")
}

impl Provider {
    pub const ALL: [Provider; 15] = [
        Provider::Google,
        Provider::Microsoft,
        Provider::ICloud,
        Provider::Yahoo,
        Provider::Gmx,
        Provider::Nextcloud,
        Provider::OwnCloud,
        Provider::Synology,
        Provider::MailboxOrg,
        Provider::Fastmail,
        Provider::CalDav,
        Provider::Exchange,
        Provider::Holidays,
        Provider::Subscription,
        Provider::Local,
    ];
    pub fn label(&self) -> &'static str {
        match self {
            Provider::Google => "Google",
            Provider::Microsoft => "Outlook / Office 365 / Exchange",
            Provider::ICloud => "iCloud",
            Provider::Yahoo => "Yahoo",
            Provider::Gmx => "GMX",
            Provider::Nextcloud => "Nextcloud",
            Provider::OwnCloud => "ownCloud",
            Provider::Synology => "Synology",
            Provider::MailboxOrg => "mailbox.org",
            Provider::Fastmail => "Fastmail",
            Provider::CalDav => tr("Other CalDAV server"),
            Provider::Exchange => "Exchange server (on-premises)",
            Provider::Holidays => "Holidays",
            Provider::Subscription => tr("Subscribe to a calendar link (ICS)"),
            Provider::Local => tr("Calendar on this computer"),
        }
    }
    pub fn default_url(&self) -> &'static str {
        match self {
            Provider::ICloud => "https://caldav.icloud.com",
            Provider::Yahoo => "https://caldav.calendar.yahoo.com",
            Provider::Gmx => "https://caldav.gmx.net",
            Provider::MailboxOrg => "https://dav.mailbox.org/caldav",
            Provider::Fastmail => "https://caldav.fastmail.com/dav/",
            Provider::Nextcloud | Provider::OwnCloud => "https://your-server/remote.php/dav",
            Provider::Synology => "https://your-nas:5001/caldav/",
            _ => "",
        }
    }
    pub fn is_caldav(&self) -> bool {
        matches!(
            self,
            Provider::ICloud
                | Provider::Yahoo
                | Provider::Gmx
                | Provider::Nextcloud
                | Provider::OwnCloud
                | Provider::Synology
                | Provider::MailboxOrg
                | Provider::Fastmail
                | Provider::CalDav
        )
    }
    pub fn help(&self) -> &'static str {
        match self {
            Provider::ICloud => "Use an app-specific password from account.apple.com → Sign-In and Security → App-Specific Passwords.",
            Provider::Yahoo => "Use an app password from Yahoo Account Security → Generate app password.",
            Provider::Gmx => "Enable POP3/IMAP access in GMX settings, then sign in with your GMX address and password.",
            Provider::Fastmail => "Use an app password with CalDAV access from Fastmail Settings → Privacy & Security.",
            Provider::Nextcloud | Provider::OwnCloud => "Replace your-server with your server address. An app password from Personal settings → Security is recommended.",
            Provider::Synology => "Replace your-nas with your NAS address. Requires the Synology Calendar package.",
            Provider::Google => "Needs a free Google Cloud OAuth client (type: Desktop app) with the Google Calendar API enabled. See the README for the 5-minute setup.",
            Provider::Microsoft => "Needs a free Azure app registration (Mobile and desktop, redirect http://localhost) with Calendars.ReadWrite. See the README.",
            Provider::Subscription => "Paste a public .ics or webcal:// link. Subscribed calendars are read-only.",
            Provider::Local => "A calendar stored only on this computer.",
            Provider::Holidays => "Public holidays for a country, kept up to date automatically (read-only).",
            Provider::Exchange => "For a company Exchange server (2013 or newer). Server: the address you use for Outlook on the web, e.g. mail.company.com. User name: DOMAIN\\user or your e-mail address. Microsoft 365 / Exchange Online accounts should use the Outlook option instead.",
            _ => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Url,
    User,
    Pass,
    ClientId,
    ClientSecret,
    Name,
}

#[derive(Debug, Default)]
pub struct AddAccount {
    pub provider: Option<Provider>,
    pub url: String,
    pub user: String,
    pub pass: String,
    pub client_id: String,
    pub client_secret: String,
    pub name: String,
    pub busy: bool,
    pub error: String,
    pub auth_url: String,
    /// Show the client ID / secret boxes (hidden once they are known).
    pub show_client: bool,
    pub holiday: Option<HolidayRegion>,
}

pub struct Details {
    pub occ: Occurrence,
    pub pending: Option<Pending>,
    pub share_open: bool,
    pub busy: bool,
}

pub struct CalForm {
    pub account_id: i64,
    pub cal_id: Option<i64>,
    pub name: String,
    pub busy: bool,
    pub error: String,
    pub confirm_delete: bool,
}

pub struct TaskEdit {
    pub task: crate::model::Task,
    pub title: String,
    pub notes: iced::widget::text_editor::Content,
    pub due: Option<NaiveDate>,
    pub list: Option<CalChoice>,
    pub picking: bool,
    pub picker_month: NaiveDate,
}

#[derive(Debug, Clone)]
pub enum TaskMsg {
    Title(String),
    Notes(iced::widget::text_editor::Action),
    TogglePicker,
    PickerNav(i32),
    Due(Option<NaiveDate>),
    List(CalChoice),
}

pub enum Modal {
    TaskEdit(Box<TaskEdit>),
    CalForm(CalForm),
    Details(Details),
    Editor(Box<Editor>),
    ColorPicker(ColorTarget),
    Settings(SettingsTab),
    AddAccount(AddAccount),
}

/// Events from outside the window: tray menu and notification buttons.
#[derive(Debug, Clone)]
pub enum Ext {
    Show,
    NewEvent,
    Quit,
    OpenEvent(i64),
    Rsvp(i64, PartStat),
    Snooze(i64, i64, i64),
    ShowNotes,
    NoteNew,
    NoteSet(i64, String),
    NoteColor(i64, u32),
    NoteDelete(i64),
    NotePin(i64),
    NoteForKey(String),
}

#[derive(Debug, Clone)]
pub enum Message {
    Ext(Ext),
    TrayReady(bool),
    Undo,
    Print,
    MonthDragStart(Occurrence, NaiveDate),
    MonthDragOver(NaiveDate),
    MonthDrop(NaiveDate),
    TaskToggle(i64, bool),
    TaskNewInput(String),
    TaskAdd,
    TaskListPick(CalChoice),
    TaskShowDone(bool),
    OpenTask(i64),
    TaskEd(TaskMsg),
    TaskSave,
    TaskDelete,
    MoveOcc(Occurrence, NaiveDateTime, NaiveDateTime),
    OpenCalForm(i64, Option<i64>),
    CalFormName(String),
    CalFormSave,
    CalFormDelete,
    CalFormDone(Result<i64, String>),
    CheckAvailability,
    AvailabilityDone(Result<Vec<(String, Result<Vec<(DateTime<Utc>, DateTime<Utc>)>, String>)>, String>),
    WindowClosed(iced::window::Id),
    SnoozeFire(i64, i64),
    SetView(ViewMode),
    Prev,
    Next,
    Today,
    GoTo(NaiveDate, Option<ViewMode>),
    SelectDate(NaiveDate),
    MiniNav(i32),
    ToggleSidebar,
    Search(String),
    ColorFilter(Option<u32>),
    ToggleCalendar(i64, bool),
    ListMore,

    OpenOcc(Occurrence),
    OpenEvent(i64),
    NewEvent(Option<NaiveDateTime>),
    NewAllDay(NaiveDate),
    CloseModal,
    BackdropClicked,
    DetailsAction(Pending),
    ScopeChosen(Scope),
    CancelPending,
    Duplicate,
    Rsvp(PartStat),
    RsvpDone(Result<(), String>),
    ToggleShare,
    Share(ShareKind),
    OpenUrl(String),
    SaveIcs(String, String),

    Ed(EdMsg),
    EditorSave,
    EditorDelete,

    OpenColorPicker(ColorTarget),
    PickColor(Option<u32>),

    OpenSettings(SettingsTab),
    SetTheme(ThemeMode),
    ApplyPreset(&'static str),
    RemoveEventColor(u32),
    AllEventColors,
    EventColorPreset(Vec<u32>),
    SetBuiltinBackground(&'static str),
    SetFirstDay(FirstDay),
    SetWeekNumbers(bool),
    SetWeekSpan(crate::settings::WeekSpan),
    Set24h(bool),
    SetDuration(i64),
    SetDefaultReminder(Reminder),
    SetDefaultCalendar(CalChoice),
    SetSyncMinutes(u64),
    SetNotifications(bool),
    SetNotifyInvites(bool),
    SetLanguage(crate::ui::dialogs::LangChoice),
    SetAutostart(bool),
    SetShowDeclined(bool),
    SetBgDim(f32),
    BrowseBackground,
    BackgroundPicked(Option<String>),
    ClearBackground,
    ImportIcs,
    ImportPicked(Option<String>),
    ImportBirthdays,
    BirthdaysPicked(Option<String>),
    ExportCalendar(i64),
    RemoveAccount(i64),
    ConfirmRemove(i64),

    OpenAddAccount,
    AddProvider(Option<Provider>),
    AddField(Field, String),
    AddSubmit,
    AddShowClient,
    AddHoliday(HolidayRegion),
    AddDone(Result<i64, String>),

    SyncNow,
    SyncAccount(i64),
    Reauth(i64),
    RaiseResult(bool),
    NoteAdd,
    SetDailySummary(bool),
    SetSummaryTime(String),
    SetWorkHours(bool),
    SetWorkStart(u32),
    SetWorkEnd(u32),
    NoteEdit(i64, iced::widget::text_editor::Action),
    NoteSetColor(i64, u32),
    NoteTogglePin(i64),
    NoteRemove(i64),
    NoteUndo,
    NoteToDesktop(i64),
    NoteToDesktopDone(Result<bool, String>),
    ReauthDone(i64, Result<(), String>),
    SyncDone(Vec<String>),
    Tick,
    Key(KeyAction),
    FocusSearch,
    Noop,
}

#[derive(Debug, Clone, Copy)]
pub enum KeyAction {
    Prev,
    Next,
    Today,
    View(ViewMode),
    New,
    Escape,
    Search,
    Undo,
    Print,
}

pub struct App {
    pub store: Store,
    pub accounts: Vec<Account>,
    pub calendars: Vec<Calendar>,
    pub cal_map: HashMap<i64, Calendar>,
    pub events: Vec<Event>,
    pub local_colors: HashMap<String, u32>,
    pub settings: Settings,
    pub view: ViewMode,
    pub cursor: NaiveDate,
    pub mini_month: NaiveDate,
    pub today: NaiveDate,
    pub search: String,
    pub color_filter: Option<u32>,
    pub occ: Vec<Occurrence>,
    pub modal: Option<Modal>,
    pub syncing: bool,
    pub resync: bool,
    pub status: String,
    pub fired: HashSet<String>,
    pub time_options: Vec<TimeOpt>,
    pub list_days: i64,
    pub confirm_remove: Option<i64>,
    pub dark: bool,
    pub last_sync: Instant,
    pub grid_scroll: scrollable::Id,
    pub search_id: text_input::Id,
    pub title_id: text_input::Id,
    pub window: Option<iced::window::Id>,
    pub tray_ok: Option<bool>,
    pub tz_state: iced::widget::combo_box::State<String>,
    pub undo: Vec<UndoEntry>,
    pub task_lists: Vec<TaskList>,
    pub tasks: Vec<crate::model::Task>,
    pub task_list: Option<i64>,
    pub show_done: bool,
    pub new_task: String,
    /// Accounts just added: after their first sync, their main calendar
    /// becomes the default for new events (if the default is still local).
    pub pending_default: Vec<i64>,
    /// Month view drag: (event, day it started on, day under the pointer).
    pub month_drag: Option<(Occurrence, NaiveDate, NaiveDate)>,
    pub notes: Vec<crate::model::Note>,
    pub note_editors: HashMap<i64, iced::widget::text_editor::Content>,
    /// The last deleted note, for "Undo".
    pub deleted_note: Option<crate::model::Note>,
}

/// What an edit changed, so it can be reversed.
pub struct UndoEntry {
    pub label: String,
    /// (calendar, uid) series touched by the edit, as they are now.
    pub keys: Vec<(i64, String)>,
    /// The rows of those series before the edit.
    pub before: Vec<Event>,
}

pub fn window_settings() -> iced::window::Settings {
    iced::window::Settings {
        size: iced::Size::new(1320.0, 860.0),
        min_size: Some(iced::Size::new(760.0, 520.0)),
        icon: iced::window::icon::from_file_data(include_bytes!("../assets/calvista-256.png"), None).ok(),
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: "calvista".into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn weekday_offset(d: NaiveDate, first: FirstDay) -> i64 {
    let a = d.weekday().num_days_from_monday() as i64;
    let b = first.weekday().num_days_from_monday() as i64;
    (a - b).rem_euclid(7)
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let store = Store::open_default().expect("cannot open the Calvista database");
        let mut settings: Settings = store
            .get_setting("settings")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        crate::i18n::set_language(&settings.language);
        // The installer (or System Settings → Autostart) may have changed it.
        settings.autostart = crate::settings::autostart_enabled();
        if !settings.migrated_1_1 {
            // 1.1: sync every minute so new invitations show up quickly.
            if settings.sync_minutes == 15 {
                settings.sync_minutes = 1;
            }
            settings.migrated_1_1 = true;
            if let Ok(s) = serde_json::to_string(&settings) {
                store.set_setting("settings", &s);
            }
        }
        if store.accounts().is_empty() {
            let id = store.add_account(&Account {
                id: 0,
                kind: AccountKind::Local,
                name: tr("On this computer").into(),
                provider: "Local".into(),
                url: String::new(),
                username: String::new(),
                client_id: String::new(),
                client_secret: String::new(),
                last_sync: None,
                last_error: None,
            });
            store.upsert_calendar(id, "local-default", "My calendar", settings.accent, false);
        }
        let today = Local::now().date_naive();
        let dark = match settings.theme {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => style::system_prefers_dark(),
        };
        let mut app = App {
            store,
            accounts: vec![],
            calendars: vec![],
            cal_map: HashMap::new(),
            events: vec![],
            local_colors: HashMap::new(),
            view: ViewMode::from_key(&settings.view),
            time_options: crate::ui::editor::time_options(settings.time_24h),
            list_days: settings.list_days,
            settings,
            cursor: today,
            mini_month: today,
            today,
            search: String::new(),
            color_filter: None,
            occ: vec![],
            modal: None,
            syncing: false,
            resync: false,
            status: String::new(),
            fired: HashSet::new(),
            confirm_remove: None,
            dark,
            last_sync: Instant::now(),
            grid_scroll: scrollable::Id::unique(),
            search_id: text_input::Id::unique(),
            title_id: text_input::Id::unique(),
            window: None,
            tray_ok: None,
            tz_state: iced::widget::combo_box::State::new(
                chrono_tz::TZ_VARIANTS.iter().map(|t| t.name().to_string()).collect(),
            ),
            undo: Vec::new(),
            task_lists: vec![],
            tasks: vec![],
            task_list: None,
            show_done: false,
            new_task: String::new(),
            pending_default: Vec::new(),
            month_drag: None,
            notes: Vec::new(),
            note_editors: HashMap::new(),
            deleted_note: None,
        };
        if let Some(local) = app.store.accounts().into_iter().find(|a| a.kind == AccountKind::Local) {
            if !app.store.task_lists().iter().any(|l| l.account_id == local.id) {
                app.store.upsert_task_list(local.id, "local-tasks", tr("Tasks"));
            }
        }
        app.reload();
        let start_hidden = std::env::args().any(|a| a == "--hidden" || (a.starts_with("--note-") && a != "--note-new"));
        let mut tasks = vec![];
        if !start_hidden {
            tasks.push(app.open_window());
        }
        let req = crate::instance::request_from_args();
        if req != "show" && req != "hidden" {
            if let Some(m) = crate::instance::to_message(&req) {
                tasks.push(Task::done(m));
            }
        }
        app.write_agenda();
        if app.accounts.iter().any(|a| a.kind != AccountKind::Local) {
            tasks.push(app.start_sync());
        }
        (app, Task::batch(tasks))
    }

    pub fn title(&self, _w: iced::window::Id) -> String {
        "Calvista".into()
    }

    /// Shows the main window, opening it if it was closed to the tray.
    pub fn open_window(&mut self) -> Task<Message> {
        if let Some(id) = self.window {
            // Un-minimize and ask for focus (enough on X11), then ask KWin,
            // which is what actually works on Wayland. Elsewhere, reopen the
            // window: a new window always comes up on top.
            return Task::batch([
                iced::window::minimize(id, false),
                iced::window::gain_focus(id),
                Task::perform(crate::raise::via_kwin(), Message::RaiseResult),
            ]);
        }
        let (id, open) = iced::window::open(window_settings());
        self.window = Some(id);
        Task::batch([open.map(|_| Message::Noop), self.scroll_grid()])
    }

    /// Header and sidebar theme, when they have their own color.
    pub fn menu_theme(&self) -> Option<Theme> {
        self.settings.menu_color.map(|m| style::build_theme(self.dark, self.settings.accent, None, Some(m)))
    }

    pub fn theme(&self, _w: iced::window::Id) -> Theme {
        style::build_theme(self.dark, self.settings.accent, self.settings.text_color, self.settings.window_color)
    }

    // ------------------------------------------------------------------ data

    /// Reads the notes again and refreshes the editors that changed.
    pub fn reload_notes(&mut self) {
        self.notes = self.store.notes();
        for n in &self.notes {
            let same = self.note_editors.get(&n.id).map(|c| c.text().trim_end_matches('\n') == n.text).unwrap_or(false);
            if !same {
                self.note_editors.insert(n.id, iced::widget::text_editor::Content::with_text(&n.text));
            }
        }
        let ids: std::collections::HashSet<i64> = self.notes.iter().map(|n| n.id).collect();
        self.note_editors.retain(|id, _| ids.contains(id));
        self.write_notes();
    }

    /// Writes notes.json for the desktop widget.
    pub fn write_notes(&self) {
        let notes: Vec<serde_json::Value> = self
            .notes
            .iter()
            .map(|n| serde_json::json!({"id": n.id, "key": n.key, "text": n.text, "color": format!("#{:06x}", n.color), "pinned": n.pinned}))
            .collect();
        let j = serde_json::json!({"notes": notes, "updated": chrono::Utc::now().timestamp()});
        let path = crate::store::data_dir().join("notes.json");
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, j.to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    pub fn reload(&mut self) {
        self.reload_notes();
        self.accounts = self.store.accounts();
        self.calendars = self.store.calendars();
        self.cal_map = self.calendars.iter().map(|c| (c.id, c.clone())).collect();
        self.events = self.store.events();
        self.local_colors = self.store.local_colors();
        self.task_lists = self.store.task_lists();
        self.tasks = self.store.tasks();
        if self.task_list.map(|id| !self.task_lists.iter().any(|l| l.id == id)).unwrap_or(true) {
            self.task_list = self.task_lists.first().map(|l| l.id);
        }
        self.recompute();
        self.write_agenda();
    }

    pub fn range(&self) -> (NaiveDate, NaiveDate) {
        let fd = self.settings.first_day;
        match self.view {
            ViewMode::Day => (self.cursor, self.cursor),
            ViewMode::Week => match self.settings.week_span {
                crate::settings::WeekSpan::Full => {
                    let s = self.cursor - Duration::days(weekday_offset(self.cursor, fd));
                    (s, s + Duration::days(6))
                }
                crate::settings::WeekSpan::Work => {
                    // Monday to Friday of the week the cursor is in; a weekend shows the next week.
                    let wd = self.cursor.weekday().num_days_from_monday() as i64;
                    let s = if wd >= 5 { self.cursor + Duration::days(7 - wd) } else { self.cursor - Duration::days(wd) };
                    (s, s + Duration::days(4))
                }
                crate::settings::WeekSpan::Three => (self.cursor, self.cursor + Duration::days(2)),
            },
            ViewMode::Month => {
                let first = self.cursor.with_day(1).unwrap();
                let s = first - Duration::days(weekday_offset(first, fd));
                (s, s + Duration::days(41))
            }
            ViewMode::Year => (
                NaiveDate::from_ymd_opt(self.cursor.year(), 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(self.cursor.year(), 12, 31).unwrap(),
            ),
            ViewMode::List => (self.cursor, self.cursor + Duration::days(self.list_days)),
            ViewMode::Tasks | ViewMode::Notes => (self.cursor, self.cursor),
        }
    }

    pub fn occurrences_between(&self, from: NaiveDate, to: NaiveDate) -> Vec<Occurrence> {
        let ctx = ColorCtx {
            calendars: &self.cal_map,
            local_colors: &self.local_colors,
        };
        let mut v = occurrences(&self.events, &ctx, from, to);
        if !self.settings.event_colors.is_empty() {
            for o in v.iter_mut() {
                o.color = style::nearest_allowed(o.color, &self.settings.event_colors);
            }
        }
        if let Some(c) = self.color_filter {
            v.retain(|o| o.color == c);
        }
        if !self.settings.show_declined {
            v.retain(|o| !o.declined);
        }
        v
    }

    /// A color as it is shown, after the Event colors setting.
    pub fn shown_color(&self, c: u32) -> u32 {
        style::nearest_allowed(c, &self.settings.event_colors)
    }

    pub fn recompute(&mut self) {
        let (a, b) = self.range();
        self.occ = self.occurrences_between(a, b);
    }

    fn save_settings(&mut self) {
        self.settings.view = self.view.key().into();
        self.settings.list_days = self.list_days;
        if let Ok(s) = serde_json::to_string(&self.settings) {
            self.store.set_setting("settings", &s);
        }
    }

    pub fn account_of_calendar(&self, cal: i64) -> Option<&Account> {
        let c = self.cal_map.get(&cal)?;
        self.accounts.iter().find(|a| a.id == c.account_id)
    }

    pub fn my_address(&self, cal: i64) -> String {
        match self.account_of_calendar(cal) {
            Some(a) if a.name.contains('@') => a.name.clone(),
            Some(a) if a.username.contains('@') => a.username.clone(),
            _ => String::new(),
        }
    }

    pub fn calendar_choices(&self, writable_only: bool) -> Vec<CalChoice> {
        self.calendars
            .iter()
            .filter(|c| !writable_only || !c.read_only)
            .map(|c| {
                let acct = self.accounts.iter().find(|a| a.id == c.account_id);
                CalChoice {
                    id: c.id,
                    label: match acct {
                        Some(a) if a.kind != AccountKind::Local => format!("{} ({})", c.name, a.name),
                        _ => c.name.clone(),
                    },
                }
            })
            .collect()
    }

    fn default_calendar(&self) -> Option<CalChoice> {
        let choices = self.calendar_choices(true);
        self.settings
            .default_calendar
            .and_then(|id| choices.iter().find(|c| c.id == id).cloned())
            .or_else(|| choices.into_iter().next())
    }

    fn event(&self, id: i64) -> Option<Event> {
        self.events.iter().find(|e| e.id == id).cloned()
    }

    fn syncs(&self, cal: i64) -> bool {
        self.account_of_calendar(cal).map(|a| a.kind.syncs_writes()).unwrap_or(false)
    }

    /// Saves a row, marking it for upload when its account syncs.
    fn put(&self, ev: &mut Event, dirty: Dirty) -> i64 {
        if self.syncs(ev.calendar_id) {
            ev.dirty = dirty;
            self.store.save_event(ev)
        } else if dirty == Dirty::Deleted {
            self.store.delete_event_row(ev.id);
            0
        } else {
            ev.dirty = Dirty::Clean;
            self.store.save_event(ev)
        }
    }

    fn after_edit(&mut self) -> Task<Message> {
        self.reload();
        if self.store.has_dirty() || self.tasks.iter().any(|t| t.dirty != Dirty::Clean) {
            self.start_sync()
        } else {
            Task::none()
        }
    }

    pub fn start_sync(&mut self) -> Task<Message> {
        if self.syncing {
            self.resync = true;
            return Task::none();
        }
        self.syncing = true;
        self.last_sync = Instant::now();
        self.status = tr("Syncing…").into();
        Task::perform(sync::sync_all(self.store.clone()), Message::SyncDone)
    }

    fn scroll_grid(&self) -> Task<Message> {
        if matches!(self.view, ViewMode::Day | ViewMode::Week) {
            let hour = if self.cursor == self.today {
                (Local::now().hour() as f32 - 1.5).max(0.0)
            } else {
                7.0
            };
            scrollable::scroll_to(
                self.grid_scroll.clone(),
                scrollable::AbsoluteOffset {
                    x: 0.0,
                    y: hour * views::HOUR_H,
                },
            )
        } else {
            Task::none()
        }
    }

    pub fn fmt_time(&self, dt: DateTime<Local>) -> String {
        if self.settings.time_24h {
            dt.format("%H:%M").to_string()
        } else {
            dt.format("%-I:%M %p").to_string()
        }
    }

    pub fn occ_when(&self, o: &Occurrence) -> String {
        let sd = o.start.date_naive();
        let ld = o.last_date();
        if o.all_day {
            if sd == ld {
                format!("{} · {}", sd.lformat("%A, %B %-d, %Y"), tr("All day"))
            } else {
                format!("{} – {} · {}", sd.lformat("%a, %b %-d"), ld.lformat("%a, %b %-d, %Y"), tr("All day"))
            }
        } else if sd == o.end.date_naive() || (o.end.time() == chrono::NaiveTime::MIN && o.end.date_naive() == sd + Duration::days(1)) {
            format!("{} · {} – {}", sd.lformat("%A, %B %-d, %Y"), self.fmt_time(o.start), self.fmt_time(o.end))
        } else {
            format!(
                "{} {} – {} {}",
                sd.lformat("%a, %b %-d"),
                self.fmt_time(o.start),
                o.end.lformat("%a, %b %-d"),
                self.fmt_time(o.end)
            )
        }
    }

    fn share_text(&self, o: &Occurrence) -> String {
        let ev = self.event(o.event_id);
        let mut s = format!("{}\n{}", o.title, self.occ_when(o));
        if !o.location.is_empty() {
            s.push_str(&format!("\n📍 {}", o.location));
        }
        if let Some(e) = ev {
            if !e.description.is_empty() {
                s.push_str(&format!("\n\n{}", e.description));
            }
        }
        s
    }

    fn occ_for_event(&self, ev: &Event) -> Option<Occurrence> {
        let ctx = ColorCtx {
            calendars: &self.cal_map,
            local_colors: &self.local_colors,
        };
        let color = ctx.color_of(ev);
        let (start, end) = if ev.all_day {
            (local_midnight(ev.start.date_naive()), local_midnight(ev.end.date_naive()))
        } else {
            (ev.start.with_timezone(&Local), ev.end.with_timezone(&Local))
        };
        Some(Occurrence {
            event_id: ev.id,
            calendar_id: ev.calendar_id,
            start,
            end,
            all_day: ev.all_day,
            title: if ev.summary.is_empty() { "(No title)".into() } else { ev.summary.clone() },
            location: ev.location.clone(),
            color,
            recurring: !ev.rrule.is_empty() || ev.recurrence_id.is_some() || !ev.series_id.is_empty(),
            orig_start: ev.recurrence_id.unwrap_or(ev.start),
            declined: ev.my_status == Some(PartStat::Declined),
        })
    }

    fn open_new(&mut self, start: DateTime<Local>, all_day: bool) {
        let Some(cal) = self.default_calendar() else {
            self.status = "Add a calendar first (Settings → Accounts).".into();
            return;
        };
        let end = start + Duration::minutes(self.settings.default_duration);
        let mut ev = Event::new(cal.id, start.with_timezone(&Utc), end.with_timezone(&Utc));
        if all_day {
            ev.all_day = true;
            ev.start = utc_midnight(start.date_naive());
            ev.end = utc_midnight(start.date_naive() + Duration::days(1));
        }
        if self.settings.default_reminder >= 0 && !all_day {
            ev.reminders = vec![self.settings.default_reminder];
        }
        let ed = Editor::from_event(&ev, true, None, None, Some(cal), None, self.settings.time_24h);
        self.modal = Some(Modal::Editor(Box::new(ed)));
    }

    fn open_editor(&mut self, occ: &Occurrence, scope: Scope) {
        let Some(ev) = self.event(occ.event_id) else { return };
        let cal = self.calendar_choices(false).into_iter().find(|c| c.id == ev.calendar_id);
        let color = self.local_colors.get(&ev.uid).copied().or(ev.color);
        let ms = self
            .account_of_calendar(ev.calendar_id)
            .map(|a| a.kind == AccountKind::Microsoft)
            .unwrap_or(false);
        let ed = if ms || ev.recurrence_id.is_some() || ev.rrule.is_empty() {
            let mut e = Editor::from_event(&ev, false, None, None, cal, color, self.settings.time_24h);
            if ms && scope == Scope::All && !ev.series_id.is_empty() {
                e.base.push_target = ev.series_id.clone();
            }
            e
        } else if scope == Scope::One {
            Editor::from_event(
                &ev,
                false,
                Some((occ.start, occ.end)),
                Some(occ.orig_start),
                cal,
                color,
                self.settings.time_24h,
            )
        } else {
            Editor::from_event(&ev, false, None, None, cal, color, self.settings.time_24h)
        };
        self.modal = Some(Modal::Editor(Box::new(ed)));
    }

    fn save_editor(&mut self) -> Task<Message> {
        let Some(Modal::Editor(ed)) = &mut self.modal else { return Task::none() };
        let cal_id = ed.calendar.as_ref().map(|c| c.id).unwrap_or(0);
        let my = match self.cal_map.get(&cal_id).and_then(|c| self.accounts.iter().find(|a| a.id == c.account_id)) {
            Some(a) if a.name.contains('@') => a.name.clone(),
            Some(a) => a.username.clone(),
            None => String::new(),
        };
        let mut ev = match ed.apply(&my) {
            Ok(e) => e,
            Err(msg) => {
                ed.error = msg;
                return Task::none();
            }
        };
        let color = ed.color;
        let is_new = ed.is_new;
        let only = ed.only_occurrence;
        let original = ed.base.clone();
        self.modal = None;
        let mut undo_keys = vec![];
        if !is_new {
            undo_keys.push((original.calendar_id, original.uid.clone()));
        }
        let undo_before = self.snapshot(&undo_keys);
        let ms = self
            .account_of_calendar(ev.calendar_id)
            .map(|a| a.kind == AccountKind::Microsoft)
            .unwrap_or(false);
        if !ms {
            // Stored with the event, so other apps (Google, CalDAV) show it too.
            ev.color = color;
        }

        if is_new {
            ev.id = 0;
            self.put(&mut ev, Dirty::Modified);
        } else if let Some(orig) = only {
            // A changed single occurrence becomes an exception row.
            let existing = self
                .events
                .iter()
                .find(|e| e.uid == original.uid && e.calendar_id == original.calendar_id && e.recurrence_id == Some(orig))
                .cloned();
            let google = self
                .account_of_calendar(original.calendar_id)
                .map(|a| a.kind == AccountKind::Google)
                .unwrap_or(false);
            let mut ex = ev.clone();
            ex.calendar_id = original.calendar_id;
            ex.rrule.clear();
            ex.exdates.clear();
            ex.recurrence_id = Some(orig);
            match existing {
                Some(e) => {
                    ex.id = e.id;
                    ex.remote_id = e.remote_id;
                    ex.etag = e.etag;
                }
                None => {
                    ex.id = 0;
                    ex.remote_id = if google { String::new() } else { original.remote_id.clone() };
                    ex.series_id = if google { original.remote_id.clone() } else { String::new() };
                }
            }
            self.put(&mut ex, Dirty::Modified);
        } else if ev.calendar_id != original.calendar_id {
            // Moving between calendars: delete from the old one, create in the new one.
            for mut old in self.events.iter().filter(|e| e.uid == original.uid && e.calendar_id == original.calendar_id).cloned().collect::<Vec<_>>() {
                self.put(&mut old, Dirty::Deleted);
            }
            ev.id = 0;
            ev.remote_id.clear();
            ev.etag.clear();
            ev.series_id.clear();
            ev.push_target.clear();
            ev.uid = format!("{}@calvista", uuid::Uuid::new_v4());
            self.put(&mut ev, Dirty::Modified);
        } else {
            self.put(&mut ev, Dirty::Modified);
        }
        if color != self.local_colors.get(&ev.uid).copied() {
            self.store.set_local_color(&ev.uid, color);
        }
        undo_keys.push((ev.calendar_id, ev.uid.clone()));
        let label = if is_new { format!("create “{}”", ev.summary) } else { format!("edit “{}”", ev.summary) };
        self.push_undo(label, undo_keys, undo_before);
        self.status = "Saved".into();
        self.after_edit()
    }

    fn delete(&mut self, occ: &Occurrence, scope: Scope) -> Task<Message> {
        let Some(mut ev) = self.event(occ.event_id) else { return Task::none() };
        let ms = self
            .account_of_calendar(ev.calendar_id)
            .map(|a| a.kind == AccountKind::Microsoft)
            .unwrap_or(false);
        let keys = vec![(ev.calendar_id, ev.uid.clone())];
        if ms && scope == Scope::All && !ev.series_id.is_empty() {
            self.undo.clear(); // an Outlook series can't be brought back once deleted
        } else {
            let before = self.snapshot(&keys);
            self.push_undo(format!("delete “{}”", occ.title), keys, before);
        }
        if ms {
            if scope == Scope::All && !ev.series_id.is_empty() {
                let sid = ev.series_id.clone();
                for e in self.events.iter().filter(|e| e.series_id == sid && e.id != ev.id) {
                    self.store.delete_event_row(e.id);
                }
                ev.push_target = sid;
            }
            self.put(&mut ev, Dirty::Deleted);
        } else {
            let series: Vec<Event> = self
                .events
                .iter()
                .filter(|e| e.uid == ev.uid && e.calendar_id == ev.calendar_id)
                .cloned()
                .collect();
            let master = series.iter().find(|e| e.recurrence_id.is_none() && !e.rrule.is_empty()).cloned();
            match (scope, master) {
                (Scope::One, Some(mut m)) => {
                    m.exdates.push(occ.orig_start);
                    self.put(&mut m, Dirty::Modified);
                    if ev.recurrence_id.is_some() {
                        self.put(&mut ev, Dirty::Deleted);
                    }
                }
                (Scope::All, Some(_)) => {
                    // Delete the master first so CalDAV removes the whole resource.
                    let mut rows = series.clone();
                    rows.sort_by_key(|e| e.recurrence_id.is_some());
                    for mut r in rows {
                        self.put(&mut r, Dirty::Deleted);
                    }
                }
                _ => {
                    self.put(&mut ev, Dirty::Deleted);
                }
            }
        }
        self.modal = None;
        self.status = "Deleted — press Ctrl+Z to undo".into();
        self.after_edit()
    }

    /// Notifies about invitations that arrived since the last sync. The first
    /// sync of each account only records what is there, so adding an account
    /// does not flood the desktop with old invitations.
    fn check_new_invites(&mut self) -> usize {
        let cutoff = Utc::now() - Duration::hours(12);
        let key = |e: &Event| format!("{}|{}", e.uid, e.recurrence_id.map(|r| r.timestamp()).unwrap_or(0));
        let mut seen: HashSet<String> = self
            .store
            .get_setting("seen_invites")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut known_accts: HashSet<i64> = self
            .store
            .get_setting("invite_accounts")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let synced: HashSet<i64> = self.accounts.iter().filter(|a| a.last_sync.is_some()).map(|a| a.id).collect();
        let mut fresh = Vec::new();
        let mut current = HashSet::new();
        for e in &self.events {
            if e.my_status.is_none() || e.cancelled || e.dirty == Dirty::Deleted {
                continue;
            }
            if e.end < cutoff && e.rrule.is_empty() {
                continue;
            }
            let Some(acct) = self.account_of_calendar(e.calendar_id).map(|a| a.id) else { continue };
            let k = key(e);
            current.insert(k.clone());
            if !seen.contains(&k) && known_accts.contains(&acct) {
                fresh.push(e.clone());
            }
        }
        if self.settings.notify_invites && !fresh.is_empty() {
            fresh.sort_by_key(|e| e.start);
            for e in fresh.iter().take(5) {
                let o = self.occ_for_event(e);
                let when = o.as_ref().map(|o| self.occ_when(o)).unwrap_or_default();
                let from = if e.organizer.is_empty() { String::new() } else { format!("\n{} {}", tr("From"), e.organizer) };
                let place = if e.location.is_empty() { String::new() } else { format!("\n{}", e.location) };
                let title = format!("{}: {}", tr("New invitation"), if e.summary.is_empty() { "(No title)" } else { &e.summary });
                let body = format!("{when}{place}{from}");
                crate::notify::show(crate::notify::Kind::Invite { event_id: e.id }, title, body);
            }
            if fresh.len() > 5 {
                crate::notify::show(
                    crate::notify::Kind::Plain,
                    format!("{} more new invitations", fresh.len() - 5),
                    String::new(),
                );
            }
            for e in &fresh {
                eprintln!("calvista: new invitation: {} (from {})", e.summary, e.organizer);
            }
        }
        let count = fresh.len();
        seen = current;
        known_accts.extend(synced);
        if let Ok(s) = serde_json::to_string(&seen) {
            self.store.set_setting("seen_invites", &s);
        }
        if let Ok(s) = serde_json::to_string(&known_accts) {
            self.store.set_setting("invite_accounts", &s);
        }
        count
    }

    fn apply_pending_default(&mut self) {
        let pending = std::mem::take(&mut self.pending_default);
        for acct_id in pending {
            let Some(acct) = self.accounts.iter().find(|a| a.id == acct_id).cloned() else { continue };
            if !acct.kind.syncs_writes() {
                continue;
            }
            let cals: Vec<&Calendar> = self.calendars.iter().filter(|c| c.account_id == acct_id && !c.read_only).collect();
            if cals.is_empty() {
                // Not synced yet; try again after the next sync.
                self.pending_default.push(acct_id);
                continue;
            }
            let main = cals
                .iter()
                .find(|c| c.remote_id.eq_ignore_ascii_case(&acct.name))
                .or_else(|| cals.iter().find(|c| c.name == "Calendar" || c.name == "Personal"))
                .unwrap_or(&cals[0]);
            let current_is_local = match self.settings.default_calendar.and_then(|id| self.account_of_calendar(id)) {
                None => true,
                Some(a) => a.kind == AccountKind::Local,
            };
            if current_is_local {
                self.settings.default_calendar = Some(main.id);
                self.status = format!("New events will go to “{}” ({})", main.name, acct.name);
                self.save_settings();
            }
        }
    }

    /// Writes the next two weeks to agenda.json for the Plasma widget.
    pub fn write_agenda(&self) {
        let today = Local::now().date_naive();
        let occ = self.occurrences_between(today, today + Duration::days(14));
        let now = Local::now();
        let mut days = Vec::new();
        for i in 0..15 {
            let d = today + Duration::days(i);
            let evs: Vec<serde_json::Value> = occ
                .iter()
                .filter(|o| o.covers(d) && (o.all_day || o.end > now))
                .map(|o| {
                    serde_json::json!({
                        "id": o.event_id,
                        "time": if o.all_day { tr("All day").to_string() } else { self.fmt_time(o.start) },
                        "title": o.title,
                        "location": o.location,
                        "color": format!("#{:06x}", o.color),
                    })
                })
                .collect();
            if evs.is_empty() {
                continue;
            }
            let label = match i {
                0 => format!("Today · {}", d.lformat("%a, %b %-d")),
                1 => format!("Tomorrow · {}", d.lformat("%a, %b %-d")),
                _ => d.lformat("%A, %B %-d").to_string(),
            };
            days.push(serde_json::json!({ "label": label, "today": i == 0, "events": evs }));
        }
        let doc = serde_json::json!({ "updated": now.to_rfc3339(), "days": days });
        let path = crate::store::data_dir().join("agenda.json");
        let text = doc.to_string();
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &text).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    pub fn task_list_choices(&self) -> Vec<CalChoice> {
        self.task_lists
            .iter()
            .map(|l| {
                let acct = self.accounts.iter().find(|a| a.id == l.account_id);
                CalChoice {
                    id: l.id,
                    label: match acct {
                        Some(a) if a.kind != AccountKind::Local => format!("{} ({})", l.name, a.name),
                        _ => l.name.clone(),
                    },
                }
            })
            .collect()
    }

    pub fn task_error(&self, list: i64) -> Option<String> {
        let acct = self.task_lists.iter().find(|l| l.id == list)?.account_id;
        self.store.get_setting(&format!("tasks_error_{acct}")).filter(|e| !e.is_empty())
    }

    fn put_task(&mut self, t: &mut crate::model::Task, dirty: Dirty) {
        let syncs = self
            .task_lists
            .iter()
            .find(|l| l.id == t.list_id)
            .and_then(|l| self.accounts.iter().find(|a| a.id == l.account_id))
            .map(|a| a.kind.syncs_writes())
            .unwrap_or(false);
        if syncs {
            t.dirty = dirty;
            self.store.save_task(t);
        } else if dirty == Dirty::Deleted {
            self.store.delete_task_row(t.id);
        } else {
            t.dirty = Dirty::Clean;
            self.store.save_task(t);
        }
    }

    fn snapshot(&self, keys: &[(i64, String)]) -> Vec<Event> {
        self.events
            .iter()
            .filter(|e| keys.iter().any(|(c, u)| *c == e.calendar_id && *u == e.uid))
            .cloned()
            .collect()
    }

    fn push_undo(&mut self, label: String, mut keys: Vec<(i64, String)>, before: Vec<Event>) {
        keys.sort();
        keys.dedup();
        self.undo.push(UndoEntry { label, keys, before });
        if self.undo.len() > 30 {
            self.undo.remove(0);
        }
    }

    fn do_undo(&mut self) -> Task<Message> {
        let Some(u) = self.undo.pop() else {
            self.status = "Nothing to undo".into();
            return Task::none();
        };
        let had: std::collections::HashSet<(i64, String)> =
            u.before.iter().map(|e| (e.calendar_id, e.uid.clone())).collect();
        let current: Vec<Event> = self.store.events();
        for (cal, uid) in &u.keys {
            for mut r in current.iter().filter(|e| e.calendar_id == *cal && e.uid == *uid).cloned() {
                if had.contains(&(*cal, uid.clone())) {
                    // Replaced below by the earlier version.
                    self.store.delete_event_row(r.id);
                } else {
                    // Created by the edit: remove it again.
                    self.put(&mut r, Dirty::Deleted);
                }
            }
        }
        for mut b in u.before {
            b.id = 0;
            b.etag.clear();
            if b.dirty == Dirty::Deleted {
                continue;
            }
            self.put(&mut b, Dirty::Modified);
        }
        self.status = format!("Undone: {}", u.label);
        self.after_edit()
    }

    /// Moves or resizes one occurrence (drag and drop in Day/Week view).
    fn move_occurrence(&mut self, occ: &Occurrence, start: DateTime<Utc>, end: DateTime<Utc>) -> Task<Message> {
        let Some(ev) = self.event(occ.event_id) else { return Task::none() };
        if self.cal_map.get(&ev.calendar_id).map(|c| c.read_only).unwrap_or(true) {
            self.status = "This calendar is read-only.".into();
            return Task::none();
        }
        let keys = vec![(ev.calendar_id, ev.uid.clone())];
        let before = self.snapshot(&keys);
        let google = self
            .account_of_calendar(ev.calendar_id)
            .map(|a| a.kind == AccountKind::Google)
            .unwrap_or(false);
        if !ev.rrule.is_empty() && ev.recurrence_id.is_none() {
            // One occurrence of a series moves: it becomes an exception.
            let existing = self
                .events
                .iter()
                .find(|e| e.uid == ev.uid && e.calendar_id == ev.calendar_id && e.recurrence_id == Some(occ.orig_start))
                .cloned();
            let mut ex = existing.unwrap_or_else(|| {
                let mut x = ev.clone();
                x.id = 0;
                x.rrule.clear();
                x.exdates.clear();
                x.recurrence_id = Some(occ.orig_start);
                x.remote_id = if google { String::new() } else { ev.remote_id.clone() };
                x.series_id = if google { ev.remote_id.clone() } else { String::new() };
                x
            });
            ex.start = start;
            ex.end = end;
            self.put(&mut ex, Dirty::Modified);
        } else {
            let mut e = ev.clone();
            e.start = start;
            e.end = end;
            e.push_target.clear();
            self.put(&mut e, Dirty::Modified);
        }
        self.push_undo(format!("move “{}”", occ.title), keys, before);
        self.status = if start == occ.start.with_timezone(&Utc) {
            format!("“{}” now ends at {}", occ.title, self.fmt_time(end.with_timezone(&Local)))
        } else {
            format!(
                "Moved “{}” to {} {}",
                occ.title,
                start.with_timezone(&Local).lformat("%a %b %-d"),
                self.fmt_time(start.with_timezone(&Local))
            )
        };
        self.after_edit()
    }

    fn cal_form_submit(&mut self, delete: bool) -> Task<Message> {
        let Some(Modal::CalForm(f)) = &mut self.modal else { return Task::none() };
        let name = f.name.trim().to_string();
        if !delete && name.is_empty() {
            f.error = "Enter a name.".into();
            return Task::none();
        }
        let Some(acct) = self.accounts.iter().find(|a| a.id == f.account_id).cloned() else { return Task::none() };
        let cal = f.cal_id.and_then(|c| self.cal_map.get(&c)).cloned();
        f.busy = true;
        f.error.clear();
        let accent = self.settings.accent;
        let store = self.store.clone();
        match acct.kind {
            AccountKind::Local | AccountKind::Subscription => {
                match (delete, &cal) {
                    (true, Some(c)) if acct.kind == AccountKind::Subscription => {
                        crate::secrets::delete(&store, acct.id);
                        store.delete_account(c.account_id);
                    }
                    (true, Some(c)) => store.delete_calendar(c.id),
                    (false, Some(c)) => store.rename_calendar(c.id, &name),
                    (false, None) => {
                        store.upsert_calendar(acct.id, &uuid::Uuid::new_v4().to_string(), &name, accent, false);
                    }
                    _ => {}
                }
                self.modal = None;
                self.reload();
                Task::none()
            }
            kind => Task::perform(
                async move {
                    let r = match (delete, &cal, kind) {
                        (false, None, AccountKind::Google) => sync::google::create_calendar(&store, &acct, &name).await,
                        (false, None, AccountKind::Microsoft) => sync::graph::create_calendar(&store, &acct, &name).await,
                        (false, None, AccountKind::Exchange) => sync::ews::create_calendar(&store, &acct, &name).await,
                        (false, Some(c), AccountKind::Exchange) => sync::ews::rename_calendar(&store, &acct, &c.remote_id, &name).await,
                        (true, Some(c), AccountKind::Exchange) => sync::ews::delete_calendar(&store, &acct, &c.remote_id).await,
                        (false, None, _) => sync::caldav::create_calendar(&store, &acct, &name, accent).await,
                        (false, Some(c), AccountKind::Google) => sync::google::rename_calendar(&store, &acct, &c.remote_id, &name).await,
                        (false, Some(c), AccountKind::Microsoft) => sync::graph::rename_calendar(&store, &acct, &c.remote_id, &name).await,
                        (false, Some(c), _) => sync::caldav::rename_calendar(&store, &acct, &c.remote_id, &name).await,
                        (true, Some(c), AccountKind::Google) => sync::google::delete_calendar(&store, &acct, &c.remote_id, !c.read_only).await,
                        (true, Some(c), AccountKind::Microsoft) => sync::graph::delete_calendar(&store, &acct, &c.remote_id).await,
                        (true, Some(c), _) => sync::caldav::delete_calendar(&store, &acct, &c.remote_id).await,
                        (true, None, _) => Ok(()),
                    };
                    match r {
                        Ok(()) => {
                            if let (true, Some(c)) = (delete, &cal) {
                                store.delete_calendar(c.id);
                            }
                            if let (false, Some(c)) = (delete, &cal) {
                                store.rename_calendar(c.id, &name);
                            }
                            Ok(acct.id)
                        }
                        Err(e) => Err(e.to_string()),
                    }
                },
                Message::CalFormDone,
            ),
        }
    }

    /// Sends the user's reply to an invitation.
    fn rsvp(&mut self, event_id: i64, status: PartStat) -> Task<Message> {
        let Some(mut ev) = self.events.iter().find(|e| e.id == event_id).cloned() else {
            return Task::none();
        };
        let Some(cal) = self.cal_map.get(&ev.calendar_id).cloned() else { return Task::none() };
        let Some(acct) = self.accounts.iter().find(|a| a.id == cal.account_id).cloned() else {
            return Task::none();
        };
        let my = if acct.name.contains('@') { acct.name.clone() } else { acct.username.clone() };
        match acct.kind {
            AccountKind::Google | AccountKind::Microsoft | AccountKind::Exchange => {
                let store = self.store.clone();
                let kind = acct.kind;
                Task::perform(
                    async move {
                        let r = match kind {
                            AccountKind::Google => sync::google::rsvp(&store, &acct, &cal.remote_id, &ev, status).await,
                            AccountKind::Exchange => sync::ews::rsvp(&store, &acct, &ev, status).await,
                            _ => sync::graph::rsvp(&store, &acct, &ev, status).await,
                        };
                        if r.is_ok() {
                            sync::set_my_status(&mut ev, &my, status);
                            store.save_event(&ev);
                        }
                        r.map_err(|e| e.to_string())
                    },
                    Message::RsvpDone,
                )
            }
            _ => {
                sync::set_my_status(&mut ev, &my, status);
                self.put(&mut ev, Dirty::Modified);
                self.update(Message::RsvpDone(Ok(())))
            }
        }
    }

    fn reminder_body(&self, o: &Occurrence) -> String {
        let mut body = if o.all_day {
            tr("All day").to_string()
        } else {
            format!("{} – {}", self.fmt_time(o.start), self.fmt_time(o.end))
        };
        if !o.location.is_empty() {
            body.push_str(&format!("\n{}", o.location));
        }
        body
    }

    /// The morning "your day" notification, once a day after the chosen time.
    fn check_daily_summary(&mut self) {
        if !self.settings.daily_summary || !self.settings.notifications {
            return;
        }
        let now = Local::now();
        let Ok(at) = chrono::NaiveTime::parse_from_str(&self.settings.summary_time, "%H:%M") else { return };
        let today = now.date_naive().to_string();
        // Only within three hours of the chosen time: a laptop opened in the
        // evening shouldn't announce the morning's events.
        let late = now.time().signed_duration_since(at);
        if late < Duration::zero() || late > Duration::hours(3) || self.store.get_setting("summary_last").as_deref() == Some(today.as_str()) {
            return;
        }
        self.store.set_setting("summary_last", &today);
        let (title, body) = self.daily_summary_text(now.date_naive());
        crate::notify::show(crate::notify::Kind::Plain, title, body);
    }

    /// Title and body of the morning summary for one day.
    pub fn daily_summary_text(&self, day: NaiveDate) -> (String, String) {
        let mut occ: Vec<_> = self.occurrences_between(day, day).into_iter().filter(|o| o.covers(day) && !o.declined).collect();
        occ.sort_by_key(|o| (!o.all_day, o.start));
        let tasks = self.tasks.iter().filter(|t| !t.done && t.due.map(|d| d <= day).unwrap_or(false)).count();
        let title = match occ.len() {
            0 => tr("Nothing on your calendar today").to_string(),
            1 => tr("Today: 1 event").to_string(),
            n => format!("{} {n} {}", tr("Today:"), tr("events")),
        };
        let mut lines: Vec<String> = occ
            .iter()
            .take(6)
            .map(|o| {
                let when = if o.all_day { tr("All day").to_string() } else { self.fmt_time(o.start) };
                format!("{when}  {}", o.title)
            })
            .collect();
        if occ.len() > 6 {
            lines.push(format!("+ {} {}", occ.len() - 6, tr("more")));
        }
        if tasks > 0 {
            lines.push(format!("{} {tasks}", tr("Tasks due:")));
        }
        (title, lines.join("\n"))
    }

    fn check_reminders(&mut self) {
        if !self.settings.notifications {
            return;
        }
        let now = Local::now();
        let occs = self.occurrences_between(self.today - Duration::days(1), self.today + Duration::days(8));
        for o in occs {
            let Some(ev) = self.events.iter().find(|e| e.id == o.event_id) else { continue };
            if o.declined {
                continue;
            }
            for m in &ev.reminders {
                let at = o.start - Duration::minutes(*m);
                if now >= at && now < at + Duration::minutes(10) {
                    let key = format!("{}-{}-{}", ev.uid, o.orig_start.timestamp(), m);
                    if self.fired.insert(key) {
                        crate::notify::show(
                            crate::notify::Kind::Reminder { event_id: o.event_id, orig_ts: o.orig_start.timestamp() },
                            o.title.clone(),
                            self.reminder_body(&o),
                        );
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------------- update

    pub fn update(&mut self, msg: Message) -> Task<Message> {
        let was_editor = matches!(self.modal, Some(Modal::Editor(_)));
        let task = self.update_inner(msg);
        if !was_editor && matches!(self.modal, Some(Modal::Editor(_))) {
            return Task::batch([task, text_input::focus(self.title_id.clone())]);
        }
        task
    }

    fn update_inner(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::SetView(v) => {
                self.view = v;
                self.search.clear();
                self.recompute();
                self.save_settings();
                return self.scroll_grid();
            }
            Message::Prev | Message::Next => {
                let fwd = matches!(msg, Message::Next);
                let step = |d: NaiveDate, days: i64, months: u32| -> NaiveDate {
                    if months > 0 {
                        if fwd {
                            d + Months::new(months)
                        } else {
                            d - Months::new(months)
                        }
                    } else if fwd {
                        d + Duration::days(days)
                    } else {
                        d - Duration::days(days)
                    }
                };
                self.cursor = match self.view {
                    ViewMode::Day => step(self.cursor, 1, 0),
                    ViewMode::Week => match self.settings.week_span {
                        crate::settings::WeekSpan::Three => step(self.cursor, 3, 0),
                        _ => step(self.cursor, 7, 0),
                    },
                    ViewMode::Month => step(self.cursor, 0, 1),
                    ViewMode::Year => step(self.cursor, 0, 12),
                    ViewMode::List => step(self.cursor, self.list_days.min(30), 0),
                    ViewMode::Tasks | ViewMode::Notes => self.cursor,
                };
                self.mini_month = self.cursor;
                self.recompute();
            }
            Message::Today => {
                self.today = Local::now().date_naive();
                self.cursor = self.today;
                self.mini_month = self.today;
                self.recompute();
                return self.scroll_grid();
            }
            Message::GoTo(d, v) => {
                self.cursor = d;
                self.mini_month = d;
                if let Some(v) = v {
                    self.view = v;
                    self.save_settings();
                }
                self.search.clear();
                self.recompute();
                return self.scroll_grid();
            }
            Message::SelectDate(d) => {
                if self.month_drag.take().is_some() {
                    return Task::none();
                }
                if self.cursor == d && self.view == ViewMode::Month {
                    let start = Local::now()
                        .with_minute(0)
                        .and_then(|t| t.with_second(0))
                        .unwrap_or_else(Local::now)
                        + Duration::hours(1);
                    let dt = local_midnight(d) + Duration::hours(start.hour() as i64);
                    self.open_new(dt, false);
                } else {
                    let (a, b) = self.range();
                    self.cursor = d;
                    if d < a || d > b {
                        self.mini_month = d;
                        self.recompute();
                    }
                }
            }
            Message::MiniNav(n) => {
                self.mini_month = if n < 0 {
                    self.mini_month - Months::new(1)
                } else {
                    self.mini_month + Months::new(1)
                };
            }
            Message::ToggleSidebar => {
                self.settings.sidebar = !self.settings.sidebar;
                self.save_settings();
            }
            Message::Search(s) => self.search = s,
            Message::FocusSearch => return text_input::focus(self.search_id.clone()),
            Message::ColorFilter(c) => {
                self.color_filter = if self.color_filter == c { None } else { c };
                self.recompute();
            }
            Message::ToggleCalendar(id, v) => {
                self.store.set_calendar_visible(id, v);
                self.reload();
            }
            Message::ListMore => {
                self.list_days += 60;
                self.recompute();
            }

            Message::OpenOcc(o) => {
                self.modal = Some(Modal::Details(Details {
                    occ: o,
                    pending: None,
                    share_open: false,
                    busy: false,
                }))
            }
            Message::OpenEvent(id) => {
                if let Some(o) = self.event(id).and_then(|e| self.occ_for_event(&e)) {
                    return self.update(Message::OpenOcc(o));
                }
            }
            Message::NewEvent(at) => {
                let start = match at {
                    Some(ndt) => Local
                        .from_local_datetime(&ndt)
                        .earliest()
                        .unwrap_or_else(Local::now),
                    None => {
                        let now = Local::now();
                        let base = local_midnight(self.cursor) + Duration::hours(now.hour() as i64 + 1);
                        if self.cursor == self.today {
                            base
                        } else {
                            local_midnight(self.cursor) + Duration::hours(9)
                        }
                    }
                };
                self.open_new(start, false);
            }
            Message::NewAllDay(d) => self.open_new(local_midnight(d), true),
            Message::CloseModal => {
                self.modal = None;
                self.confirm_remove = None;
            }
            Message::BackdropClicked => {
                match self.modal {
                    Some(Modal::Details(_)) => self.modal = None,
                    Some(Modal::TaskEdit(_)) => return self.update(Message::TaskSave),
                    Some(Modal::CalForm(ref f)) if !f.busy => self.modal = None,
                    Some(Modal::ColorPicker(
                        ColorTarget::Accent
                        | ColorTarget::TextColor
                        | ColorTarget::MenuColor
                        | ColorTarget::WindowColor
                        | ColorTarget::AddEventColor,
                    )) => {
                        self.modal = Some(Modal::Settings(SettingsTab::Appearance))
                    }
                    Some(Modal::ColorPicker(_)) => self.modal = None,
                    _ => {}
                }
            }
            Message::DetailsAction(p) => {
                if let Some(Modal::Details(d)) = &mut self.modal {
                    let occ = d.occ.clone();
                    if p == Pending::Edit && !occ.recurring {
                        self.open_editor(&occ, Scope::All);
                    } else {
                        d.pending = Some(p);
                    }
                }
            }
            Message::CancelPending => {
                if let Some(Modal::Details(d)) = &mut self.modal {
                    d.pending = None;
                }
            }
            Message::ScopeChosen(scope) => {
                if let Some(Modal::Details(d)) = &self.modal {
                    let occ = d.occ.clone();
                    match d.pending {
                        Some(Pending::Edit) => self.open_editor(&occ, scope),
                        Some(Pending::Delete) => return self.delete(&occ, scope),
                        None => {}
                    }
                }
            }
            Message::Duplicate => {
                if let Some(Modal::Details(d)) = &self.modal {
                    if let Some(ev) = self.event(d.occ.event_id) {
                        let mut copy = ev.clone();
                        copy.id = 0;
                        copy.uid = format!("{}@calvista", uuid::Uuid::new_v4());
                        copy.remote_id.clear();
                        copy.etag.clear();
                        copy.recurrence_id = None;
                        copy.series_id.clear();
                        copy.my_status = None;
                        copy.organizer.clear();
                        let dur = d.occ.end - d.occ.start;
                        if !ev.all_day {
                            copy.start = d.occ.start.with_timezone(&Utc);
                            copy.end = copy.start + dur;
                        }
                        let cal = self
                            .calendar_choices(true)
                            .into_iter()
                            .find(|c| c.id == ev.calendar_id)
                            .or_else(|| self.default_calendar());
                        if let Some(c) = &cal {
                            copy.calendar_id = c.id;
                        }
                        let color = self.local_colors.get(&ev.uid).copied();
                        let mut ed = Editor::from_event(&copy, true, None, None, cal, color, self.settings.time_24h);
                        ed.title = format!("{} (copy)", ev.summary);
                        self.modal = Some(Modal::Editor(Box::new(ed)));
                    }
                }
            }
            Message::Rsvp(status) => {
                let Some(Modal::Details(d)) = &mut self.modal else { return Task::none() };
                d.busy = true;
                let id = d.occ.event_id;
                return self.rsvp(id, status);
            }
            Message::RsvpDone(r) => {
                match r {
                    Ok(()) => {
                        self.status = "Reply sent".into();
                        self.modal = None;
                    }
                    Err(e) => {
                        self.status = format!("Could not send reply: {e}");
                        if let Some(Modal::Details(d)) = &mut self.modal {
                            d.busy = false;
                        }
                    }
                }
                return self.after_edit();
            }
            Message::ToggleShare => {
                if let Some(Modal::Details(d)) = &mut self.modal {
                    d.share_open = !d.share_open;
                }
            }
            Message::Share(kind) => {
                let Some(Modal::Details(d)) = &self.modal else { return Task::none() };
                let occ = d.occ.clone();
                let text = self.share_text(&occ);
                let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
                match kind {
                    ShareKind::Copy => {
                        self.status = "Copied to clipboard".into();
                        return iced::clipboard::write(text);
                    }
                    ShareKind::WhatsApp => {
                        let _ = open::that_detached(format!("https://wa.me/?text={}", enc(&text)));
                    }
                    ShareKind::Email => {
                        let body = enc(&text).replace('+', "%20");
                        let subj = enc(&occ.title).replace('+', "%20");
                        let _ = open::that_detached(format!("mailto:?subject={subj}&body={body}"));
                    }
                    ShareKind::Ics => {
                        if let Some(ev) = self.event(occ.event_id) {
                            let rows: Vec<&Event> = self
                                .events
                                .iter()
                                .filter(|e| e.uid == ev.uid && e.calendar_id == ev.calendar_id)
                                .collect();
                            let ics = crate::ics::serialize(&rows);
                            let name = format!("{}.ics", sanitize(&occ.title));
                            return Task::done(Message::SaveIcs(name, ics));
                        }
                    }
                }
            }
            Message::SaveIcs(name, content) => {
                return Task::perform(
                    async move {
                        let f = rfd::AsyncFileDialog::new()
                            .set_file_name(&name)
                            .add_filter("iCalendar", &["ics"])
                            .save_file()
                            .await;
                        match f {
                            Some(h) => std::fs::write(h.path(), content).is_ok(),
                            None => false,
                        }
                    },
                    |ok| {
                        if ok {
                            Message::Noop
                        } else {
                            Message::Noop
                        }
                    },
                );
            }
            Message::OpenUrl(u) => {
                let _ = open::that_detached(u);
            }

            Message::Ed(m) => {
                if let Some(Modal::Editor(ed)) = &mut self.modal {
                    ed.update(m);
                }
            }
            Message::EditorSave => return self.save_editor(),
            Message::EditorDelete => {
                if let Some(Modal::Editor(ed)) = &self.modal {
                    let ev = ed.base.clone();
                    if let Some(o) = self.occ_for_event(&ev) {
                        let only = ed.only_occurrence;
                        let mut o = o;
                        if let Some(orig) = only {
                            o.orig_start = orig;
                        }
                        let scope = if only.is_some() {
                            Scope::One
                        } else if !ev.push_target.is_empty() {
                            Scope::All
                        } else if !ev.series_id.is_empty() {
                            Scope::One
                        } else {
                            Scope::All
                        };
                        return self.delete(&o, scope);
                    }
                }
            }

            Message::OpenColorPicker(t) => {
                self.modal = Some(Modal::ColorPicker(t));
            }
            Message::PickColor(c) => {
                if let Some(Modal::ColorPicker(t)) = &self.modal {
                    match *t {
                        ColorTarget::Calendar(id) => {
                            if let Some(c) = c {
                                self.store.set_calendar_color(id, c);
                            }
                            self.modal = None;
                            self.reload();
                        }
                        ColorTarget::Accent => {
                            if let Some(c) = c {
                                self.settings.accent = c;
                                self.settings.preset = "Custom".into();
                            }
                            self.save_settings();
                            self.modal = Some(Modal::Settings(SettingsTab::Appearance));
                        }
                        ColorTarget::TextColor => {
                            self.settings.text_color = c;
                            self.settings.preset = "Custom".into();
                            self.save_settings();
                            self.modal = Some(Modal::Settings(SettingsTab::Appearance));
                        }
                        ColorTarget::AddEventColor => {
                            if let Some(c) = c {
                                if !self.settings.event_colors.contains(&c) {
                                    self.settings.event_colors.push(c);
                                }
                            }
                            self.save_settings();
                            self.recompute();
                            self.modal = Some(Modal::Settings(SettingsTab::Appearance));
                        }
                        ColorTarget::MenuColor => {
                            self.settings.menu_color = c;
                            self.settings.preset = "Custom".into();
                            self.save_settings();
                            self.modal = Some(Modal::Settings(SettingsTab::Appearance));
                        }
                        ColorTarget::WindowColor => {
                            self.settings.window_color = c;
                            self.settings.preset = "Custom".into();
                            self.save_settings();
                            self.modal = Some(Modal::Settings(SettingsTab::Appearance));
                        }
                        ColorTarget::Editor => {}
                    }
                }
            }

            Message::OpenSettings(tab) => {
                self.confirm_remove = None;
                self.modal = Some(Modal::Settings(tab));
            }
            Message::ApplyPreset(name) => {
                if let Some(p) = crate::themes::find(name) {
                    self.settings.accent = p.accent;
                    self.settings.menu_color = p.menu;
                    self.settings.window_color = p.window;
                    self.settings.text_color = None;
                    // Keep a picture of the user's own unless the theme brings one.
                    if !p.background.is_empty() || self.settings.background.starts_with("builtin:") {
                        self.settings.background = p.background.to_string();
                    }
                    self.settings.preset = p.name.to_string();
                    return self.update(Message::SetTheme(p.mode));
                }
            }
            Message::RemoveEventColor(c) => {
                self.settings.event_colors.retain(|x| *x != c);
                self.save_settings();
                self.recompute();
            }
            Message::AllEventColors => {
                self.settings.event_colors.clear();
                self.save_settings();
                self.recompute();
            }
            Message::EventColorPreset(v) => {
                self.settings.event_colors = v;
                self.save_settings();
                self.recompute();
            }
            Message::SetBuiltinBackground(id) => {
                self.settings.background = format!("builtin:{id}");
                self.settings.preset = "Custom".into();
                self.save_settings();
            }
            Message::SetTheme(t) => {
                self.settings.theme = t;
                self.dark = match t {
                    ThemeMode::Dark => true,
                    ThemeMode::Light => false,
                    ThemeMode::System => style::system_prefers_dark(),
                };
                self.save_settings();
            }
            Message::SetFirstDay(f) => {
                self.settings.first_day = f;
                self.save_settings();
                self.recompute();
            }
            Message::SetWeekSpan(w) => {
                self.settings.week_span = w;
                self.save_settings();
                self.recompute();
            }
            Message::SetWeekNumbers(b) => {
                self.settings.week_numbers = b;
                self.save_settings();
            }
            Message::Set24h(b) => {
                self.settings.time_24h = b;
                self.time_options = crate::ui::editor::time_options(b);
                self.save_settings();
            }
            Message::SetDuration(m) => {
                self.settings.default_duration = m;
                self.save_settings();
            }
            Message::SetDefaultReminder(r) => {
                self.settings.default_reminder = r.0;
                self.save_settings();
            }
            Message::SetDefaultCalendar(c) => {
                self.settings.default_calendar = Some(c.id);
                self.save_settings();
            }
            Message::SetSyncMinutes(m) => {
                self.settings.sync_minutes = m;
                self.save_settings();
            }
            Message::SetNotifications(b) => {
                self.settings.notifications = b;
                self.save_settings();
            }
            Message::SetLanguage(l) => {
                self.settings.language = l.code.to_string();
                crate::i18n::set_language(l.code);
                self.save_settings();
                self.write_agenda();
            }
            Message::SetNotifyInvites(b) => {
                self.settings.notify_invites = b;
                self.save_settings();
            }
            Message::SetAutostart(b) => match crate::settings::set_autostart(b) {
                Ok(()) => {
                    self.settings.autostart = b;
                    self.save_settings();
                }
                Err(e) => self.status = format!("Could not change start-at-login: {e}"),
            },
            Message::SetShowDeclined(b) => {
                self.settings.show_declined = b;
                self.save_settings();
                self.recompute();
            }
            Message::SetBgDim(v) => {
                self.settings.background_dim = v;
                self.save_settings();
            }
            Message::BrowseBackground => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp", "gif"])
                            .pick_file()
                            .await
                            .map(|h| h.path().to_string_lossy().to_string())
                    },
                    Message::BackgroundPicked,
                );
            }
            Message::BackgroundPicked(p) => {
                if let Some(p) = p {
                    self.settings.background = p;
                    self.settings.preset = "Custom".into();
                    self.save_settings();
                }
            }
            Message::ClearBackground => {
                self.settings.background.clear();
                self.save_settings();
            }
            Message::ImportIcs => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("iCalendar", &["ics", "ical", "ifb"])
                            .pick_file()
                            .await
                            .map(|h| h.path().to_string_lossy().to_string())
                    },
                    Message::ImportPicked,
                );
            }
            Message::ImportPicked(p) => {
                let Some(p) = p else { return Task::none() };
                let Some(cal) = self.default_calendar() else { return Task::none() };
                match std::fs::read_to_string(&p) {
                    Ok(text) => {
                        let evs = crate::ics::parse(&text);
                        let n = evs.len();
                        for mut e in evs {
                            e.calendar_id = cal.id;
                            e.remote_id.clear();
                            e.etag.clear();
                            self.put(&mut e, Dirty::Modified);
                        }
                        self.status = format!("Imported {n} events into {}", cal.label);
                        return self.after_edit();
                    }
                    Err(e) => self.status = format!("Import failed: {e}"),
                }
            }
            Message::ImportBirthdays => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("Contacts", &["vcf", "vcard"])
                            .pick_file()
                            .await
                            .map(|h| h.path().to_string_lossy().to_string())
                    },
                    Message::BirthdaysPicked,
                );
            }
            Message::BirthdaysPicked(p) => {
                let Some(p) = p else { return Task::none() };
                let text = match std::fs::read_to_string(&p) {
                    Ok(t) => t,
                    Err(e) => {
                        self.status = format!("Could not read the contacts file: {e}");
                        return Task::none();
                    }
                };
                let people = crate::ics::vcard_birthdays(&text);
                let local = self
                    .accounts
                    .iter()
                    .find(|a| a.kind == AccountKind::Local)
                    .map(|a| a.id)
                    .unwrap_or_else(|| {
                        self.store.add_account(&Account {
                            id: 0,
                            kind: AccountKind::Local,
                            name: "On this computer".into(),
                            provider: "Local".into(),
                            url: String::new(),
                            username: String::new(),
                            client_id: String::new(),
                            client_secret: String::new(),
                            last_sync: None,
                            last_error: None,
                        })
                    });
                let cal = self.store.upsert_calendar(local, "local-birthdays", "Birthdays", 0xE91E63, false);
                let existing: std::collections::HashSet<String> =
                    self.store.events_for_calendar(cal).into_iter().map(|e| e.uid).collect();
                let mut added = 0;
                for (name, date) in people {
                    let uid = format!("bday-{}-{}@calvista", date.format("%m%d"), name.to_lowercase().replace(' ', "-"));
                    if existing.contains(&uid) {
                        continue;
                    }
                    let mut e = Event::new(cal, utc_midnight(date), utc_midnight(date + Duration::days(1)));
                    e.uid = uid;
                    e.all_day = true;
                    e.summary = format!("{name}'s birthday");
                    e.rrule = "FREQ=YEARLY".into();
                    e.reminders = vec![0];
                    self.store.save_event(&e);
                    added += 1;
                }
                self.status = format!("Added {added} birthdays to the “Birthdays” calendar");
                self.reload();
            }
            Message::ExportCalendar(id) => {
                let rows: Vec<&Event> = self
                    .events
                    .iter()
                    .filter(|e| e.calendar_id == id && e.dirty != Dirty::Deleted)
                    .collect();
                let ics = crate::ics::serialize(&rows);
                let name = self.cal_map.get(&id).map(|c| sanitize(&c.name)).unwrap_or_default();
                return Task::done(Message::SaveIcs(format!("{name}.ics"), ics));
            }
            Message::RemoveAccount(id) => self.confirm_remove = Some(id),
            Message::ConfirmRemove(id) => {
                crate::secrets::delete(&self.store, id);
                self.store.delete_account(id);
                self.confirm_remove = None;
                self.reload();
            }

            Message::OpenAddAccount => {
                let a = AddAccount {
                    client_id: String::new(),
                    ..Default::default()
                };
                self.modal = Some(Modal::AddAccount(a));
            }
            Message::AddProvider(p) => {
                if let Some(Modal::AddAccount(a)) = &mut self.modal {
                    a.provider = p;
                    a.error.clear();
                    a.auth_url.clear();
                    a.busy = false;
                    if let Some(p) = p {
                        a.url = p.default_url().to_string();
                        match p {
                            Provider::Google => {
                                a.client_id = self.settings.google_id();
                                a.client_secret = self.settings.google_secret();
                                a.show_client = a.client_id.is_empty() || a.client_secret.is_empty();
                            }
                            Provider::Microsoft => {
                                a.client_id = self.settings.ms_id();
                                a.show_client = a.client_id.is_empty();
                            }
                            Provider::Local => a.name = tr("New calendar").into(),
                            _ => {}
                        }
                    }
                }
            }
            Message::AddField(f, v) => {
                if let Some(Modal::AddAccount(a)) = &mut self.modal {
                    match f {
                        Field::Url => a.url = v,
                        Field::User => a.user = v,
                        Field::Pass => a.pass = v,
                        Field::ClientId => a.client_id = v.trim().to_string(),
                        Field::ClientSecret => a.client_secret = v.trim().to_string(),
                        Field::Name => a.name = v,
                    }
                }
            }
            Message::AddSubmit => return self.add_submit(),
            Message::AddHoliday(r) => {
                if let Some(Modal::AddAccount(a)) = &mut self.modal {
                    a.holiday = Some(r);
                }
            }
            Message::AddShowClient => {
                if let Some(Modal::AddAccount(a)) = &mut self.modal {
                    a.show_client = true;
                }
            }
            Message::AddDone(r) => match r {
                Ok(id) => {
                    self.pending_default.push(id);
                    self.modal = None;
                    self.reload();
                    return Task::done(Message::SyncAccount(id));
                }
                Err(e) => {
                    if let Some(Modal::AddAccount(a)) = &mut self.modal {
                        a.busy = false;
                        a.error = e;
                    }
                }
            },

            Message::SyncNow => return self.start_sync(),
            Message::SetDailySummary(b) => {
                self.settings.daily_summary = b;
                self.save_settings();
            }
            Message::SetSummaryTime(t) => {
                self.settings.summary_time = t;
                self.save_settings();
            }
            Message::SetWorkHours(b) => {
                self.settings.work_hours = b;
                self.save_settings();
            }
            Message::SetWorkStart(h) => {
                self.settings.work_start = h.min(self.settings.work_end.saturating_sub(1));
                self.save_settings();
            }
            Message::SetWorkEnd(h) => {
                self.settings.work_end = h.max(self.settings.work_start + 1);
                self.save_settings();
            }
            Message::NoteAdd => {
                // New notes take the color of the newest one, like a pad of paper.
                let color = self.notes.iter().max_by_key(|n| n.updated).map(|n| n.color).unwrap_or(crate::model::NOTE_COLORS[0]);
                let id = self.store.add_note("", color);
                let _ = id;
                self.reload_notes();
            }
            Message::NoteEdit(id, action) => {
                let edit = action.is_edit();
                if let Some(c) = self.note_editors.get_mut(&id) {
                    c.perform(action);
                    if edit {
                        let t = c.text().trim_end_matches('\n').to_string();
                        self.store.set_note_text(id, &t);
                        if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
                            n.text = t;
                        }
                        self.write_notes();
                    }
                }
            }
            Message::NoteSetColor(id, c) => {
                self.store.set_note_color(id, c);
                self.reload_notes();
            }
            Message::NoteTogglePin(id) => {
                let pinned = self.notes.iter().find(|n| n.id == id).map(|n| !n.pinned).unwrap_or(true);
                self.store.set_note_pinned(id, pinned);
                self.reload_notes();
            }
            Message::NoteRemove(id) => {
                self.deleted_note = self.notes.iter().find(|n| n.id == id).cloned();
                self.store.delete_note(id);
                self.reload_notes();
            }
            Message::NoteToDesktop(id) => {
                let Some(key) = self.notes.iter().find(|n| n.id == id).map(|n| n.key.clone()) else { return Task::none() };
                return Task::perform(crate::desktop::put_note(key), |r| Message::NoteToDesktopDone(r.map_err(|e| e.to_string())));
            }
            Message::NoteToDesktopDone(r) => {
                self.status = match r {
                    Ok(true) => tr("The note is on your desktop.").to_string(),
                    Ok(false) => tr("That note is already on your desktop.").to_string(),
                    Err(e) => format!("{}: {e}", tr("Couldn't put the note on the desktop (this needs KDE Plasma, with widgets unlocked)")),
                };
            }
            Message::NoteUndo => {
                if let Some(n) = self.deleted_note.take() {
                    self.store.restore_note(&n);
                    self.reload_notes();
                }
            }
            Message::RaiseResult(ok) => {
                let on_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
                if !ok && on_wayland {
                    if let Some(id) = self.window.take() {
                        return Task::batch([iced::window::close(id), self.open_window()]);
                    }
                }
            }
            Message::Reauth(id) => {
                let Some(acct) = self.accounts.iter().find(|a| a.id == id).cloned() else { return Task::none() };
                let google = acct.kind == AccountKind::Google;
                let (cid, secret) = if !acct.client_id.is_empty() {
                    (acct.client_id.clone(), acct.client_secret.clone())
                } else if google {
                    (self.settings.google_id(), self.settings.google_secret())
                } else {
                    (self.settings.ms_id(), String::new())
                };
                let provider = if google { sync::oauth::GOOGLE } else { sync::oauth::MICROSOFT };
                let (url, pending) = match sync::oauth::begin(provider, &cid, &secret) {
                    Ok(x) => x,
                    Err(e) => {
                        self.status = format!("{}: {e}", tr("Couldn't start signing in"));
                        return Task::none();
                    }
                };
                let _ = open::that_detached(&url);
                self.status = tr("Finish signing in in your browser…").to_string();
                let store = self.store.clone();
                let expected = acct.name.clone();
                return Task::perform(
                    async move {
                        let tok = sync::oauth::finish(pending).await.map_err(|e| e.to_string())?;
                        let refresh = tok.refresh_token.clone().ok_or("the provider did not return a refresh token")?;
                        let email = if google {
                            sync::google::account_email(&tok.access_token).await
                        } else {
                            sync::graph::account_email(&tok.access_token).await
                        }
                        .map_err(|e| e.to_string())?;
                        if !email.eq_ignore_ascii_case(&expected) {
                            return Err(format!("you signed in as {email}, but this account is {expected}"));
                        }
                        crate::secrets::set(&store, id, &refresh);
                        store.set_setting(&format!("tasks_error_{id}"), "");
                        Ok(())
                    },
                    move |r| Message::ReauthDone(id, r),
                );
            }
            Message::ReauthDone(id, r) => match r {
                Ok(()) => {
                    self.status = tr("Signed in again.").to_string();
                    return Task::done(Message::SyncAccount(id));
                }
                Err(e) => self.status = format!("{}: {e}", tr("Sign-in failed")),
            },
            Message::SyncAccount(id) => {
                if let Some(acct) = self.store.account(id) {
                    if self.syncing {
                        self.resync = true;
                        return Task::none();
                    }
                    self.syncing = true;
                    self.status = format!("Syncing {}…", acct.name);
                    let store = self.store.clone();
                    return Task::perform(
                        async move {
                            match sync::sync_account(store, acct).await {
                                Ok(()) => vec![],
                                Err(e) => vec![e],
                            }
                        },
                        Message::SyncDone,
                    );
                }
            }
            Message::SyncDone(errs) => {
                self.syncing = false;
                self.reload();
                self.apply_pending_default();
                let new_invites = self.check_new_invites();
                self.status = if errs.is_empty() {
                    let mut s = format!("{} {}", tr("Synced at"), self.fmt_time(Local::now()));
                    if new_invites > 0 {
                        s.push_str(&format!(
                            " · {new_invites} new invitation{} added",
                            if new_invites == 1 { "" } else { "s" }
                        ));
                    }
                    s
                } else {
                    let pending = if self.store.has_dirty() { " Changes are saved and will sync later." } else { "" };
                    format!("Sync problem — {}.{pending}", errs[0])
                };
                if self.resync {
                    self.resync = false;
                    return self.start_sync();
                }
            }
            Message::Tick => {
                let t = Local::now().date_naive();
                if t != self.today {
                    self.today = t;
                    self.recompute();
                }
                if self.settings.theme == ThemeMode::System {
                    self.dark = style::system_prefers_dark();
                }
                self.check_reminders();
                self.check_daily_summary();
                self.write_agenda();
                let due = self.settings.sync_minutes > 0
                    && self.last_sync.elapsed().as_secs() >= self.settings.sync_minutes * 60
                    && self.accounts.iter().any(|a| a.kind != AccountKind::Local);
                if due {
                    return self.start_sync();
                }
            }
            Message::Key(k) => {
                if self.modal.is_some() {
                    if matches!(k, KeyAction::Escape) {
                        self.modal = None;
                    }
                    return Task::none();
                }
                // On the Notes board, letters are for writing: a note that
                // isn't clicked into yet must not turn "n" into a new event.
                if self.view == ViewMode::Notes {
                    return match k {
                        KeyAction::Search => self.update(Message::FocusSearch),
                        KeyAction::Undo => self.update(Message::NoteUndo),
                        KeyAction::Print => self.update(Message::Print),
                        _ => Task::none(),
                    };
                }
                return match k {
                    KeyAction::Prev => self.update(Message::Prev),
                    KeyAction::Next => self.update(Message::Next),
                    KeyAction::Today => self.update(Message::Today),
                    KeyAction::View(v) => self.update(Message::SetView(v)),
                    KeyAction::New => self.update(Message::NewEvent(None)),
                    KeyAction::Search => self.update(Message::FocusSearch),
                    KeyAction::Undo => self.do_undo(),
                    KeyAction::Print => self.update(Message::Print),
                    KeyAction::Escape => {
                        self.month_drag = None;
                        self.search.clear();
                        self.color_filter = None;
                        self.recompute();
                        Task::none()
                    }
                };
            }
            Message::Noop => {}
            Message::Undo => return self.do_undo(),
            Message::MonthDragStart(o, d) => self.month_drag = Some((o, d, d)),
            Message::MonthDragOver(d) => {
                if let Some(m) = &mut self.month_drag {
                    m.2 = d;
                }
            }
            Message::MonthDrop(d) => {
                let Some((occ, from, _)) = self.month_drag.take() else { return Task::none() };
                if d == from {
                    return self.update(Message::OpenOcc(occ));
                }
                let shift = d - from;
                let (start, end) = if occ.all_day {
                    (utc_midnight(occ.start_date() + shift), utc_midnight(occ.last_date() + shift + Duration::days(1)))
                } else {
                    let to_utc = |n: NaiveDateTime| {
                        Local.from_local_datetime(&n).earliest().unwrap_or_else(Local::now).with_timezone(&Utc)
                    };
                    (to_utc(occ.start.naive_local() + shift), to_utc(occ.end.naive_local() + shift))
                };
                self.cursor = d;
                return self.move_occurrence(&occ, start, end);
            }
            Message::TaskToggle(id, done) => {
                if let Some(mut t) = self.tasks.iter().find(|t| t.id == id).cloned() {
                    t.done = done;
                    t.completed = done.then(Utc::now);
                    self.put_task(&mut t, Dirty::Modified);
                    return self.after_edit();
                }
            }
            Message::TaskNewInput(s) => self.new_task = s,
            Message::TaskAdd => {
                let title = self.new_task.trim().to_string();
                if let (false, Some(list)) = (title.is_empty(), self.task_list) {
                    let mut t = crate::model::Task::new(list, &title);
                    self.put_task(&mut t, Dirty::Modified);
                    self.new_task.clear();
                    return self.after_edit();
                }
            }
            Message::TaskListPick(c) => self.task_list = Some(c.id),
            Message::TaskShowDone(b) => self.show_done = b,
            Message::OpenTask(id) => {
                if let Some(t) = self.tasks.iter().find(|t| t.id == id).cloned() {
                    let list = self.task_list_choices().into_iter().find(|c| c.id == t.list_id);
                    self.modal = Some(Modal::TaskEdit(Box::new(TaskEdit {
                        title: t.title.clone(),
                        notes: iced::widget::text_editor::Content::with_text(&t.notes),
                        due: t.due,
                        list,
                        picking: false,
                        picker_month: t.due.unwrap_or(self.today),
                        task: t,
                    })));
                }
            }
            Message::TaskEd(m) => {
                if let Some(Modal::TaskEdit(te)) = &mut self.modal {
                    match m {
                        TaskMsg::Title(s) => te.title = s,
                        TaskMsg::Notes(a) => te.notes.perform(a),
                        TaskMsg::TogglePicker => te.picking = !te.picking,
                        TaskMsg::PickerNav(n) => {
                            te.picker_month = if n < 0 { te.picker_month - Months::new(1) } else { te.picker_month + Months::new(1) }
                        }
                        TaskMsg::Due(d) => {
                            te.due = d;
                            te.picking = false;
                        }
                        TaskMsg::List(c) => te.list = Some(c),
                    }
                }
            }
            Message::TaskSave => {
                if let Some(Modal::TaskEdit(te)) = self.modal.take() {
                    let mut t = te.task.clone();
                    t.title = te.title.trim().to_string();
                    t.notes = te.notes.text().trim_end().to_string();
                    t.due = te.due;
                    let new_list = te.list.map(|c| c.id).unwrap_or(t.list_id);
                    if new_list != t.list_id {
                        // Moving between lists: delete here, create there.
                        let mut old = te.task.clone();
                        self.put_task(&mut old, Dirty::Deleted);
                        t.id = 0;
                        t.remote_id.clear();
                        t.etag.clear();
                        t.uid = format!("{}@calvista", uuid::Uuid::new_v4());
                        t.list_id = new_list;
                    }
                    self.put_task(&mut t, Dirty::Modified);
                    return self.after_edit();
                }
            }
            Message::TaskDelete => {
                if let Some(Modal::TaskEdit(te)) = self.modal.take() {
                    let mut t = te.task.clone();
                    self.put_task(&mut t, Dirty::Deleted);
                    self.status = format!("Deleted task “{}”", t.title);
                    return self.after_edit();
                }
            }
            Message::Print => {
                self.status = match crate::print::open(self) {
                    Ok(()) => "Opened a printable page in your browser".into(),
                    Err(e) => format!("Could not open the print page: {e}"),
                };
            }
            Message::OpenCalForm(account_id, cal_id) => {
                let name = cal_id.and_then(|c| self.cal_map.get(&c)).map(|c| c.name.clone()).unwrap_or_default();
                self.modal = Some(Modal::CalForm(CalForm { account_id, cal_id, name, busy: false, error: String::new(), confirm_delete: false }));
            }
            Message::CalFormName(n) => {
                if let Some(Modal::CalForm(f)) = &mut self.modal {
                    f.name = n;
                }
            }
            Message::CalFormSave => return self.cal_form_submit(false),
            Message::CalFormDelete => {
                if let Some(Modal::CalForm(f)) = &mut self.modal {
                    if !f.confirm_delete {
                        f.confirm_delete = true;
                        return Task::none();
                    }
                }
                return self.cal_form_submit(true);
            }
            Message::CalFormDone(r) => match r {
                Ok(acct) => {
                    self.modal = None;
                    self.reload();
                    return Task::done(Message::SyncAccount(acct));
                }
                Err(e) => {
                    if let Some(Modal::CalForm(f)) = &mut self.modal {
                        f.busy = false;
                        f.error = e;
                    }
                }
            },
            Message::CheckAvailability => {
                let Some(Modal::Editor(ed)) = &mut self.modal else { return Task::none() };
                let emails = ed.invitee_list();
                let cal = ed.calendar.as_ref().map(|c| c.id).unwrap_or(0);
                let Some(acct) = self.cal_map.get(&cal).and_then(|c| self.accounts.iter().find(|a| a.id == c.account_id)).cloned() else {
                    return Task::none();
                };
                if !matches!(acct.kind, AccountKind::Google | AccountKind::Microsoft | AccountKind::Exchange | AccountKind::CalDav) {
                    ed.availability = Some(Err(tr("Checking availability needs a calendar on a server (Google, Outlook, Exchange or CalDAV).").to_string()));
                    return Task::none();
                }
                let day = ed.start_date;
                let from = local_midnight(day).with_timezone(&Utc);
                let to = local_midnight(day + Duration::days(1)).with_timezone(&Utc);
                ed.checking = true;
                let store = self.store.clone();
                return Task::perform(
                    async move {
                        let r = match acct.kind {
                            AccountKind::Google => sync::google::free_busy(&store, &acct, &emails, from, to).await,
                            AccountKind::Exchange => sync::ews::free_busy(&store, &acct, &emails, from, to).await,
                            AccountKind::CalDav => sync::caldav::free_busy(&store, &acct, &emails, from, to).await,
                            _ => sync::graph::free_busy(&store, &acct, &emails, from, to).await,
                        };
                        r.map_err(|e| e.to_string())
                    },
                    Message::AvailabilityDone,
                );
            }
            Message::AvailabilityDone(r) => {
                if let Some(Modal::Editor(ed)) = &mut self.modal {
                    ed.checking = false;
                    ed.availability = Some(r);
                }
            }
            Message::MoveOcc(occ, s, e) => {
                let to_utc = |n: NaiveDateTime| {
                    Local.from_local_datetime(&n).earliest().unwrap_or_else(Local::now).with_timezone(&Utc)
                };
                return self.move_occurrence(&occ, to_utc(s), to_utc(e));
            }
            Message::TrayReady(ok) => {
                self.tray_ok = Some(ok);
                if !ok && self.window.is_none() {
                    return self.open_window();
                }
            }
            Message::WindowClosed(id) => {
                if self.window == Some(id) {
                    self.window = None;
                    self.modal = None;
                    if self.tray_ok != Some(true) {
                        return iced::exit();
                    }
                }
            }
            Message::SnoozeFire(event_id, ts) => {
                let occ = self
                    .occurrences_between(self.today - Duration::days(1), self.today + Duration::days(2))
                    .into_iter()
                    .find(|o| o.event_id == event_id && o.orig_start.timestamp() == ts);
                if let Some(o) = occ {
                    crate::notify::show(
                        crate::notify::Kind::Reminder { event_id, orig_ts: ts },
                        o.title.clone(),
                        self.reminder_body(&o),
                    );
                }
            }
            Message::Ext(e) => match e {
                Ext::Show => return self.open_window(),
                Ext::NewEvent => {
                    let t = self.open_window();
                    let n = self.update(Message::NewEvent(None));
                    return Task::batch([t, n, text_input::focus(self.title_id.clone())]);
                }
                Ext::Quit => return iced::exit(),
                Ext::ShowNotes => {
                    let v = self.update(Message::SetView(ViewMode::Notes));
                    return Task::batch([v, self.open_window()]);
                }
                Ext::NoteNew => {
                    let v = self.update(Message::SetView(ViewMode::Notes));
                    let a = self.update(Message::NoteAdd);
                    return Task::batch([v, a, self.open_window()]);
                }
                Ext::NoteSet(id, text) => {
                    if self.notes.iter().any(|n| n.id == id) {
                        self.store.set_note_text(id, &text);
                    } else {
                        // The widget added a note while Calvista was closed.
                        self.store.add_note(&text, crate::model::NOTE_COLORS[0]);
                    }
                    self.reload_notes();
                }
                Ext::NoteColor(id, c) => {
                    self.store.set_note_color(id, c);
                    self.reload_notes();
                }
                Ext::NoteDelete(id) => return self.update(Message::NoteRemove(id)),
                Ext::NotePin(id) => return self.update(Message::NoteTogglePin(id)),
                Ext::NoteForKey(key) => {
                    // A single-note widget was added: give it a fresh note.
                    if !self.notes.iter().any(|n| n.key == key) {
                        self.store.add_note_with_key("", crate::model::NOTE_COLORS[0], &key);
                        self.reload_notes();
                    }
                }
                Ext::OpenEvent(id) => {
                    let t = self.open_window();
                    let n = self.update(Message::OpenEvent(id));
                    return Task::batch([t, n]);
                }
                Ext::Rsvp(id, st) => return self.rsvp(id, st),
                Ext::Snooze(id, ts, mins) => {
                    self.status = format!("Snoozed for {mins} minutes");
                    return Task::perform(
                        async move { tokio::time::sleep(std::time::Duration::from_secs(mins as u64 * 60)).await },
                        move |_| Message::SnoozeFire(id, ts),
                    );
                }
            },
        }
        Task::none()
    }

    fn add_submit(&mut self) -> Task<Message> {
        let Some(Modal::AddAccount(a)) = &mut self.modal else { return Task::none() };
        let Some(p) = a.provider else { return Task::none() };
        a.error.clear();
        let store = self.store.clone();
        if p.is_caldav() {
            if a.user.trim().is_empty() || a.pass.is_empty() || a.url.contains("your-") {
                a.error = "Fill in the server address, user name and password.".into();
                return Task::none();
            }
            a.busy = true;
            let (url, user, pass) = (a.url.trim().to_string(), a.user.trim().to_string(), a.pass.clone());
            let label = p.label().to_string();
            return Task::perform(
                async move {
                    let (home, cals) = sync::caldav::connect(&url, &user, &pass).await.map_err(|e| e.to_string())?;
                    let id = store.add_account(&Account {
                        id: 0,
                        kind: AccountKind::CalDav,
                        name: user.clone(),
                        provider: label,
                        url: home,
                        username: user,
                        client_id: String::new(),
                        client_secret: String::new(),
                        last_sync: None,
                        last_error: None,
                    });
                    crate::secrets::set(&store, id, &pass);
                    for c in cals.into_iter().filter(|c| c.events) {
                        store.upsert_calendar(id, &c.href, &c.name, c.color.unwrap_or(0x1E88E5), c.read_only);
                    }
                    Ok(id)
                },
                Message::AddDone,
            );
        }
        if p == Provider::Holidays {
            let Some(r) = a.holiday else {
                a.error = "Choose a country.".into();
                return Task::none();
            };
            let name = format!("Holidays – {}", r.name);
            let url = holiday_url(r.id);
            let id = store.add_account(&Account {
                id: 0,
                kind: AccountKind::Subscription,
                name: name.clone(),
                provider: "Holidays".into(),
                url: url.clone(),
                username: String::new(),
                client_id: String::new(),
                client_secret: String::new(),
                last_sync: None,
                last_error: None,
            });
            store.upsert_calendar(id, &url, &name, 0x43A047, true);
            return Task::done(Message::AddDone(Ok(id)));
        }
        if p == Provider::Exchange {
            if a.user.trim().is_empty() || a.pass.is_empty() || a.url.trim().is_empty() {
                a.error = "Fill in the server address, user name and password.".into();
                return Task::none();
            }
            a.busy = true;
            let (url, user, pass) = (a.url.trim().to_string(), a.user.trim().to_string(), a.pass.clone());
            return Task::perform(
                async move {
                    sync::ews::Ews::connect(&url, &user, &pass).await.map_err(|e| e.to_string())?;
                    let email = if user.contains('@') { user.clone() } else { String::new() };
                    let id = store.add_account(&Account {
                        id: 0,
                        kind: AccountKind::Exchange,
                        name: if email.is_empty() { user.clone() } else { email },
                        provider: "Exchange".into(),
                        url: sync::ews::normalize_url(&url),
                        username: user,
                        client_id: String::new(),
                        client_secret: String::new(),
                        last_sync: None,
                        last_error: None,
                    });
                    crate::secrets::set(&store, id, &pass);
                    Ok(id)
                },
                Message::AddDone,
            );
        }
        match p {
            Provider::Google | Provider::Microsoft => {
                if a.client_id.is_empty() || (p == Provider::Google && a.client_secret.is_empty()) {
                    a.error = "Enter the client ID (and for Google, the client secret).".into();
                    return Task::none();
                }
                let google = p == Provider::Google;
                use crate::settings::{BUILTIN_GOOGLE_ID, BUILTIN_MS_ID};
                if google {
                    if Some(a.client_id.as_str()) != BUILTIN_GOOGLE_ID.map(str::trim) {
                        self.settings.google_client_id = a.client_id.clone();
                        self.settings.google_client_secret = a.client_secret.clone();
                    }
                } else if Some(a.client_id.as_str()) != BUILTIN_MS_ID.map(str::trim) {
                    self.settings.ms_client_id = a.client_id.clone();
                }
                let Some(Modal::AddAccount(a)) = &mut self.modal else { return Task::none() };
                let provider = if google { sync::oauth::GOOGLE } else { sync::oauth::MICROSOFT };
                let secret = if google { a.client_secret.clone() } else { String::new() };
                let (url, pending) = match sync::oauth::begin(provider, &a.client_id, &secret) {
                    Ok(x) => x,
                    Err(e) => {
                        a.error = e.to_string();
                        return Task::none();
                    }
                };
                a.busy = true;
                a.auth_url = url.clone();
                let _ = open::that_detached(&url);
                let cid = a.client_id.clone();
                let task = Task::perform(
                    async move {
                        let tok = sync::oauth::finish(pending).await.map_err(|e| e.to_string())?;
                        let refresh = tok.refresh_token.clone().ok_or("the provider did not return a refresh token")?;
                        let email = if google {
                            sync::google::account_email(&tok.access_token).await
                        } else {
                            sync::graph::account_email(&tok.access_token).await
                        }
                        .map_err(|e| e.to_string())?;
                        let id = store.add_account(&Account {
                            id: 0,
                            kind: if google { AccountKind::Google } else { AccountKind::Microsoft },
                            name: email.clone(),
                            provider: if google { "Google".into() } else { "Microsoft".into() },
                            url: String::new(),
                            username: email,
                            client_id: cid,
                            client_secret: secret,
                            last_sync: None,
                            last_error: None,
                        });
                        crate::secrets::set(&store, id, &refresh);
                        Ok(id)
                    },
                    Message::AddDone,
                );
                self.save_settings();
                task
            }
            Provider::Subscription => {
                let url = a.url.trim().to_string();
                if !(url.starts_with("http") || url.starts_with("webcal")) {
                    a.error = "Enter a link starting with https:// or webcal://".into();
                    return Task::none();
                }
                let name = if a.name.trim().is_empty() { "Subscribed calendar".to_string() } else { a.name.trim().to_string() };
                let id = store.add_account(&Account {
                    id: 0,
                    kind: AccountKind::Subscription,
                    name: name.clone(),
                    provider: "Subscription".into(),
                    url: url.clone(),
                    username: String::new(),
                    client_id: String::new(),
                    client_secret: String::new(),
                    last_sync: None,
                    last_error: None,
                });
                store.upsert_calendar(id, &url.replacen("webcal://", "https://", 1), &name, 0x8E24AA, true);
                Task::done(Message::AddDone(Ok(id)))
            }
            Provider::Local => {
                let name = if a.name.trim().is_empty() { tr("New calendar").to_string() } else { a.name.trim().to_string() };
                let acct = self
                    .accounts
                    .iter()
                    .find(|a| a.kind == AccountKind::Local)
                    .map(|a| a.id)
                    .unwrap_or_else(|| {
                        store.add_account(&Account {
                            id: 0,
                            kind: AccountKind::Local,
                            name: tr("On this computer").into(),
                            provider: "Local".into(),
                            url: String::new(),
                            username: String::new(),
                            client_id: String::new(),
                            client_secret: String::new(),
                            last_sync: None,
                            last_error: None,
                        })
                    });
                store.upsert_calendar(acct, &uuid::Uuid::new_v4().to_string(), &name, self.settings.accent, false);
                self.modal = None;
                self.reload();
                Task::none()
            }
            _ => Task::none(),
        }
    }

    // ------------------------------------------------------------------ view

    pub fn view(&self, _w: iced::window::Id) -> Element<'_, Message> {
        let body: Element<Message> = if !self.search.trim().is_empty() {
            views::search_results(self)
        } else {
            match self.view {
                ViewMode::Month => views::month_view(self),
                ViewMode::Week => views::time_view(self, self.settings.week_span.days()),
                ViewMode::Day => views::time_view(self, 1),
                ViewMode::Year => views::year_view(self),
                ViewMode::List => views::list_view(self),
                ViewMode::Tasks => views::tasks_view(self),
                ViewMode::Notes => views::notes_view(self),
            }
        };
        let mut main_row = row![];
        if self.settings.sidebar {
            main_row = main_row.push(match self.menu_theme() {
                Some(t) => Element::from(
                    iced::widget::themer(t, container(views::sidebar(self)).height(Fill).style(style::panel(1.0)))
                        .text_color(|t: &Theme| t.palette().text),
                ),
                None => views::sidebar(self),
            });
        }
        main_row = main_row.push(container(body).width(Fill).height(Fill));
        let bg_handle = crate::themes::background(&self.settings.background);
        let has_bg = bg_handle.is_some();
        let alpha = if has_bg { self.settings.background_dim } else { 1.0 };
        let header: Element<Message> = match self.menu_theme() {
            Some(t) => iced::widget::themer(t, container(views::header(self)).width(Fill).style(style::panel(1.0)))
                .text_color(|t: &Theme| t.palette().text)
                .into(),
            None => views::header(self),
        };
        let content = column![header, main_row.height(Fill), views::status_bar(self)];
        let content = container(content).width(Fill).height(Fill).style(style::panel(alpha));
        let base: Element<Message> = if has_bg {
            stack![
                image(bg_handle.unwrap())
                    .content_fit(iced::ContentFit::Cover)
                    .width(Fill)
                    .height(Fill),
                content
            ]
            .into()
        } else {
            content.into()
        };

        // Keep the same widget tree with or without a dialog so scroll
        // positions underneath are preserved.
        let overlay: Element<Message> = match &self.modal {
            None => Space::new(0, 0).into(),
            Some(m) => {
                let dialog = dialogs::view(self, m);
                opaque(
                    mouse_area(
                        container(opaque(dialog))
                            .width(Fill)
                            .height(Fill)
                            .center(Fill)
                            .style(|_| container::Style {
                                background: Some(iced::Color::from_rgba(0.0, 0.0, 0.0, 0.45).into()),
                                ..Default::default()
                            }),
                    )
                    .on_press(Message::BackdropClicked),
                )
            }
        };
        stack![base, overlay].into()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let keys = keyboard::on_key_press(|key, mods| {
            use keyboard::key::Named;
            use keyboard::Key;
            let a = match key.as_ref() {
                Key::Named(Named::ArrowLeft) | Key::Named(Named::PageUp) => KeyAction::Prev,
                Key::Named(Named::ArrowRight) | Key::Named(Named::PageDown) => KeyAction::Next,
                Key::Named(Named::Escape) => KeyAction::Escape,
                Key::Named(Named::Home) => KeyAction::Today,
                Key::Character("f") if mods.control() => KeyAction::Search,
                Key::Character("n") if mods.control() => KeyAction::New,
                Key::Character("z") if mods.control() => KeyAction::Undo,
                Key::Character("p") if mods.control() => KeyAction::Print,
                _ if mods.control() || mods.alt() || mods.logo() => return None,
                Key::Character("t") => KeyAction::Today,
                Key::Character("d") | Key::Character("1") => KeyAction::View(ViewMode::Day),
                Key::Character("w") | Key::Character("2") => KeyAction::View(ViewMode::Week),
                Key::Character("m") | Key::Character("3") => KeyAction::View(ViewMode::Month),
                Key::Character("y") | Key::Character("4") => KeyAction::View(ViewMode::Year),
                Key::Character("l") | Key::Character("5") => KeyAction::View(ViewMode::List),
                Key::Character("k") | Key::Character("6") => KeyAction::View(ViewMode::Tasks),
                Key::Character("o") | Key::Character("7") => KeyAction::View(ViewMode::Notes),
                Key::Character("n") => KeyAction::New,
                Key::Character("/") => KeyAction::Search,
                _ => return None,
            };
            Some(Message::Key(a))
        });
        let tick = iced::time::every(std::time::Duration::from_secs(20)).map(|_| Message::Tick);
        let closed = iced::window::close_events().map(Message::WindowClosed);
        Subscription::batch([keys, tick, closed, crate::bus::subscription()])
    }
}

pub fn sanitize(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { ' ' })
        .collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        "event".into()
    } else {
        t
    }
}
