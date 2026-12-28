use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AccountKind {
    Local,
    CalDav,
    Google,
    Microsoft,
    Subscription,
    /// On-premises Exchange server (EWS).
    Exchange,
}

impl AccountKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            AccountKind::Local => "local",
            AccountKind::CalDav => "caldav",
            AccountKind::Google => "google",
            AccountKind::Microsoft => "microsoft",
            AccountKind::Subscription => "subscription",
            AccountKind::Exchange => "exchange",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "caldav" => AccountKind::CalDav,
            "google" => AccountKind::Google,
            "microsoft" => AccountKind::Microsoft,
            "subscription" => AccountKind::Subscription,
            "exchange" => AccountKind::Exchange,
            _ => AccountKind::Local,
        }
    }
    /// Whether local edits must be pushed to a server.
    pub fn syncs_writes(&self) -> bool {
        matches!(self, AccountKind::CalDav | AccountKind::Google | AccountKind::Microsoft | AccountKind::Exchange)
    }
}

#[derive(Debug, Clone)]
pub struct Account {
    pub id: i64,
    pub kind: AccountKind,
    /// Display name, usually the e-mail address.
    pub name: String,
    /// Provider label: "iCloud", "Nextcloud", "Google", ...
    pub provider: String,
    pub url: String,
    pub username: String,
    pub client_id: String,
    pub client_secret: String,
    pub last_sync: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Calendar {
    pub id: i64,
    pub account_id: i64,
    pub remote_id: String,
    pub name: String,
    pub color: u32,
    pub visible: bool,
    pub read_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartStat {
    NeedsAction,
    Accepted,
    Declined,
    Tentative,
}

impl PartStat {
    pub fn ical(&self) -> &'static str {
        match self {
            PartStat::NeedsAction => "NEEDS-ACTION",
            PartStat::Accepted => "ACCEPTED",
            PartStat::Declined => "DECLINED",
            PartStat::Tentative => "TENTATIVE",
        }
    }
    pub fn from_ical(s: &str) -> Self {
        match s.to_ascii_uppercase().as_str() {
            "ACCEPTED" => PartStat::Accepted,
            "DECLINED" => PartStat::Declined,
            "TENTATIVE" => PartStat::Tentative,
            _ => PartStat::NeedsAction,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            PartStat::NeedsAction => "Awaiting reply",
            PartStat::Accepted => "Accepted",
            PartStat::Declined => "Declined",
            PartStat::Tentative => "Maybe",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attendee {
    pub email: String,
    pub name: String,
    pub status: PartStat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dirty {
    Clean = 0,
    Modified = 1,
    Deleted = 2,
}

impl Dirty {
    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => Dirty::Modified,
            2 => Dirty::Deleted,
            _ => Dirty::Clean,
        }
    }
}

/// One stored event row. A recurring series is one row with `rrule` set; a
/// modified single occurrence is an extra row with the same `uid` and
/// `recurrence_id` set.
///
/// All-day events are stored as midnight UTC of their date, with an exclusive
/// end date (also midnight UTC).
#[derive(Debug, Clone)]
pub struct Event {
    pub id: i64,
    pub calendar_id: i64,
    pub uid: String,
    pub remote_id: String,
    pub etag: String,
    pub summary: String,
    pub location: String,
    pub description: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    pub tzid: String,
    pub rrule: String,
    pub exdates: Vec<DateTime<Utc>>,
    pub recurrence_id: Option<DateTime<Utc>>,
    /// Google `recurringEventId` / Microsoft `seriesMasterId`.
    pub series_id: String,
    pub color: Option<u32>,
    pub organizer: String,
    pub attendees: Vec<Attendee>,
    /// Minutes before start.
    pub reminders: Vec<i64>,
    pub cancelled: bool,
    /// The user's own reply when they were invited (None = own event).
    pub my_status: Option<PartStat>,
    /// Microsoft: id to send the change to instead of `remote_id` (series edits).
    pub push_target: String,
    /// Video-call join link (Meet, Teams, Zoom…).
    pub meeting_url: String,
    /// Ask the provider to create a Meet / Teams call on the next upload.
    pub add_meeting: bool,
    pub dirty: Dirty,
}

impl Event {
    pub fn new(calendar_id: i64, start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        Event {
            id: 0,
            calendar_id,
            uid: format!("{}@calvista", uuid::Uuid::new_v4()),
            remote_id: String::new(),
            etag: String::new(),
            summary: String::new(),
            location: String::new(),
            description: String::new(),
            start,
            end,
            all_day: false,
            tzid: String::new(),
            rrule: String::new(),
            exdates: vec![],
            recurrence_id: None,
            series_id: String::new(),
            color: None,
            organizer: String::new(),
            attendees: vec![],
            reminders: vec![],
            cancelled: false,
            my_status: None,
            push_target: String::new(),
            meeting_url: String::new(),
            add_meeting: false,
            dirty: Dirty::Clean,
        }
    }

    pub fn is_recurring(&self) -> bool {
        !self.rrule.is_empty()
    }
}

/// One concrete appearance of an event on the calendar, in local time.
#[derive(Debug, Clone)]
pub struct Occurrence {
    pub event_id: i64,
    pub calendar_id: i64,
    pub start: DateTime<Local>,
    pub end: DateTime<Local>,
    pub all_day: bool,
    pub title: String,
    pub location: String,
    pub color: u32,
    /// Part of a recurring series (master instance or Microsoft instance).
    pub recurring: bool,
    /// Original start of this instance (used for exceptions).
    pub orig_start: DateTime<Utc>,
    pub declined: bool,
}

impl Occurrence {
    pub fn start_date(&self) -> NaiveDate {
        self.start.date_naive()
    }
    /// Last day the occurrence covers (inclusive).
    pub fn last_date(&self) -> NaiveDate {
        let end = if self.all_day || self.end > self.start {
            self.end - chrono::Duration::seconds(1)
        } else {
            self.end
        };
        end.date_naive().max(self.start_date())
    }
    pub fn covers(&self, d: NaiveDate) -> bool {
        d >= self.start_date() && d <= self.last_date()
    }
}

pub fn utc_midnight(d: NaiveDate) -> DateTime<Utc> {
    Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
}

pub fn local_midnight(d: NaiveDate) -> DateTime<Local> {
    let ndt = d.and_hms_opt(0, 0, 0).unwrap();
    Local
        .from_local_datetime(&ndt)
        .earliest()
        .unwrap_or_else(|| Local.from_utc_datetime(&ndt))
}

pub fn local_tz_name() -> String {
    if let Ok(tz) = std::env::var("TZ") {
        let tz = tz.trim_start_matches(':');
        if tz.parse::<chrono_tz::Tz>().is_ok() {
            return tz.to_string();
        }
    }
    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into())
}

/// Finds a video-call link in free text (location or notes).
pub fn find_meeting_link(text: &str) -> Option<String> {
    const HOSTS: [&str; 7] = [
        "meet.google.com",
        "teams.microsoft.com",
        "teams.live.com",
        "zoom.us",
        "webex.com",
        "whereby.com",
        "meet.jit.si",
    ];
    text.split(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '"' || c == '(' || c == ')')
        .filter(|w| w.starts_with("https://"))
        .find(|w| HOSTS.iter().any(|h| w.contains(h)))
        .map(|w| w.trim_end_matches(['.', ',', ';']).to_string())
}

impl Event {
    pub fn join_link(&self) -> Option<String> {
        if !self.meeting_url.is_empty() {
            return Some(self.meeting_url.clone());
        }
        find_meeting_link(&self.location).or_else(|| find_meeting_link(&self.description))
    }
}

#[derive(Debug, Clone)]
pub struct TaskList {
    pub id: i64,
    pub account_id: i64,
    pub remote_id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Task {
    pub id: i64,
    pub list_id: i64,
    pub uid: String,
    pub remote_id: String,
    pub etag: String,
    pub title: String,
    pub notes: String,
    pub due: Option<NaiveDate>,
    pub done: bool,
    pub completed: Option<DateTime<Utc>>,
    pub dirty: Dirty,
}

impl Task {
    pub fn new(list_id: i64, title: &str) -> Self {
        Task {
            id: 0,
            list_id,
            uid: format!("{}@calvista", uuid::Uuid::new_v4()),
            remote_id: String::new(),
            etag: String::new(),
            title: title.to_string(),
            notes: String::new(),
            due: None,
            done: false,
            completed: None,
            dirty: Dirty::Clean,
        }
    }
}


/// A sticky note (kept on this computer; also shown by the desktop widget).
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub id: i64,
    pub text: String,
    pub color: u32,
    pub pinned: bool,
    pub updated: i64,
    /// Lasting name a desktop widget uses to find its note.
    pub key: String,
}

/// Sticky-note paper colors (no green).
pub const NOTE_COLORS: [u32; 5] = [0xFFF59D, 0xF8BBD0, 0xB3E5FC, 0xD1C4E9, 0xFFCC80];
