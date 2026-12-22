//! Event editor state and conversion to/from stored events.

#[allow(unused_imports)]
use crate::i18n::{t as tr, LFormat};
use crate::model::{local_midnight, utc_midnight, Attendee, Event, PartStat};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use iced::widget::text_editor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeOpt {
    pub minutes: u32,
    pub h24: bool,
}

impl std::fmt::Display for TimeOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (h, m) = (self.minutes / 60, self.minutes % 60);
        if self.h24 {
            write!(f, "{h:02}:{m:02}")
        } else {
            let (h12, ap) = match h {
                0 => (12, "AM"),
                1..=11 => (h, "AM"),
                12 => (12, "PM"),
                _ => (h - 12, "PM"),
            };
            write!(f, "{h12}:{m:02} {ap}")
        }
    }
}

pub fn time_options(h24: bool) -> Vec<TimeOpt> {
    (0..96).map(|i| TimeOpt { minutes: i * 15, h24 }).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Never,
    Daily,
    Weekdays,
    Weekly,
    Biweekly,
    Monthly,
    Yearly,
    Custom,
}

impl Repeat {
    pub const ALL: [Repeat; 8] = [
        Repeat::Never,
        Repeat::Daily,
        Repeat::Weekdays,
        Repeat::Weekly,
        Repeat::Biweekly,
        Repeat::Monthly,
        Repeat::Yearly,
        Repeat::Custom,
    ];
}

impl std::fmt::Display for Repeat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Repeat::Never => tr("Does not repeat"),
            Repeat::Daily => tr("Every day"),
            Repeat::Weekdays => tr("Every weekday (Mon–Fri)"),
            Repeat::Weekly => tr("Every week"),
            Repeat::Biweekly => tr("Every 2 weeks"),
            Repeat::Monthly => tr("Every month"),
            Repeat::Yearly => tr("Every year"),
            Repeat::Custom => tr("Custom rule…"),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatEnd {
    Never,
    OnDate,
    After,
}

impl RepeatEnd {
    pub const ALL: [RepeatEnd; 3] = [RepeatEnd::Never, RepeatEnd::OnDate, RepeatEnd::After];
}

impl std::fmt::Display for RepeatEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RepeatEnd::Never => tr("Forever"),
            RepeatEnd::OnDate => tr("Until a date"),
            RepeatEnd::After => tr("A number of times"),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reminder(pub i64);

impl Reminder {
    pub fn options() -> Vec<Reminder> {
        [-1, 0, 5, 10, 15, 30, 60, 120, 1440, 2880, 10080]
            .into_iter()
            .map(Reminder)
            .collect()
    }
}

impl std::fmt::Display for Reminder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            m if m < 0 => f.write_str(tr("No reminder")),
            0 => f.write_str(tr("At start time")),
            m if m % 10080 == 0 => write!(f, "{} {}", m / 10080, if m == 10080 { tr("week before") } else { tr("weeks before") }),
            m if m % 1440 == 0 => write!(f, "{} {}", m / 1440, if m == 1440 { tr("day before") } else { tr("days before") }),
            m if m % 60 == 0 => write!(f, "{} {}", m / 60, if m == 60 { tr("hour before") } else { tr("hours before") }),
            m => write!(f, "{m} {}", tr("minutes before")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalChoice {
    pub id: i64,
    pub label: String,
}

impl std::fmt::Display for CalChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateField {
    Start,
    End,
    Until,
}

#[derive(Debug, Clone)]
pub enum EdMsg {
    Title(String),
    Location(String),
    Notes(text_editor::Action),
    AllDay(bool),
    PickDate(DateField),
    PickerNav(i32),
    Picked(NaiveDate),
    StartTime(TimeOpt),
    EndTime(TimeOpt),
    Calendar(CalChoice),
    Repeat(Repeat),
    RepeatEnd(RepeatEnd),
    Count(String),
    Custom(String),
    ReminderAt(usize, Reminder),
    AddReminder,
    RemoveReminder(usize),
    Tz(String),
    ToggleTz,
    Invitees(String),
    ToggleColor,
    AddMeeting(bool),
    Quick(String),
    QuickApply,
    Color(Option<u32>),
}

pub struct Editor {
    pub base: Event,
    pub is_new: bool,
    /// Editing only one occurrence of a series: its original start.
    pub only_occurrence: Option<DateTime<Utc>>,
    pub title: String,
    pub location: String,
    pub notes: text_editor::Content,
    pub all_day: bool,
    pub start_date: NaiveDate,
    pub start_time: TimeOpt,
    pub end_date: NaiveDate,
    pub end_time: TimeOpt,
    pub calendar: Option<CalChoice>,
    pub repeat: Repeat,
    pub repeat_end: RepeatEnd,
    pub until: NaiveDate,
    pub count: String,
    pub custom: String,
    pub reminders: Vec<Reminder>,
    /// IANA zone the start/end times are entered in.
    pub tz: String,
    pub tz_open: bool,
    pub color: Option<u32>,
    pub invitees: String,
    pub picking: Option<DateField>,
    pub picker_month: NaiveDate,
    pub color_open: bool,
    pub add_meeting: bool,
    /// Quick-add sentence (new events only).
    pub quick: String,
    /// Free/busy lookup for the invitees: None = not checked yet.
    pub availability: Option<Result<Vec<(String, Result<Vec<(DateTime<Utc>, DateTime<Utc>)>, String>)>, String>>,
    pub checking: bool,
    pub error: String,
}

fn snap(dt: DateTime<Local>, h24: bool) -> TimeOpt {
    let m = dt.hour() * 60 + dt.minute();
    TimeOpt {
        minutes: (m / 15 * 15).min(23 * 60 + 45),
        h24,
    }
}

fn weekday_code(d: NaiveDate) -> &'static str {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"][d.weekday().num_days_from_monday() as usize]
}

impl Editor {
    /// `times`: start/end to show (an occurrence's times when editing one instance).
    pub fn from_event(
        ev: &Event,
        is_new: bool,
        times: Option<(DateTime<Local>, DateTime<Local>)>,
        only_occurrence: Option<DateTime<Utc>>,
        calendar: Option<CalChoice>,
        color: Option<u32>,
        h24: bool,
    ) -> Self {
        let local_tz = crate::model::local_tz_name();
        let (s, e) = times.unwrap_or_else(|| {
            if ev.all_day {
                (local_midnight(ev.start.date_naive()), local_midnight(ev.end.date_naive()))
            } else {
                (ev.start.with_timezone(&Local), ev.end.with_timezone(&Local))
            }
        });
        let (start_date, end_date) = if ev.all_day {
            let sd = s.date_naive();
            let ed = (e.date_naive() - Duration::days(1)).max(sd);
            (sd, ed)
        } else {
            (s.date_naive(), e.date_naive())
        };
        let mut ed = Editor {
            base: ev.clone(),
            is_new,
            only_occurrence,
            title: ev.summary.clone(),
            location: ev.location.clone(),
            notes: text_editor::Content::with_text(&ev.description),
            all_day: ev.all_day,
            start_date,
            start_time: snap(s, h24),
            end_date,
            end_time: snap(e, h24),
            calendar,
            repeat: Repeat::Never,
            repeat_end: RepeatEnd::Never,
            until: start_date + Duration::days(90),
            count: "10".into(),
            custom: String::new(),
            reminders: if ev.reminders.is_empty() { vec![] } else { ev.reminders.iter().map(|m| Reminder(*m)).collect() },
            tz: local_tz.clone(),
            tz_open: false,
            color,
            invitees: ev.attendees.iter().map(|a| a.email.clone()).collect::<Vec<_>>().join(", "),
            picking: None,
            picker_month: start_date,
            color_open: false,
            add_meeting: false,
            quick: String::new(),
            availability: None,
            checking: false,
            error: String::new(),
        };
        if only_occurrence.is_none() {
            ed.load_rrule(&ev.rrule);
        }
        // Show times in the event's own time zone when it differs from ours.
        if !ev.all_day && !ev.tzid.is_empty() {
            if let Some(tz) = crate::ics::resolve_tz(&ev.tzid) {
                if tz.name() != local_tz && !crate::ics::is_utc_name(tz.name()) {
                    let st = s.with_timezone(&tz);
                    let en = e.with_timezone(&tz);
                    ed.tz = tz.name().to_string();
                    ed.start_date = st.date_naive();
                    ed.end_date = en.date_naive();
                    ed.start_time.minutes = ((st.hour() * 60 + st.minute()) / 15 * 15).min(23 * 60 + 45);
                    ed.end_time.minutes = ((en.hour() * 60 + en.minute()) / 15 * 15).min(23 * 60 + 45);
                    ed.picker_month = ed.start_date;
                }
            }
        }
        ed
    }

    fn load_rrule(&mut self, rule: &str) {
        let rule = rule.trim().trim_start_matches("RRULE:");
        if rule.is_empty() {
            return;
        }
        let mut freq = "";
        let mut interval = "1";
        let mut byday = "";
        let mut simple = true;
        let mut core = vec![];
        for part in rule.split(';') {
            let Some((k, v)) = part.split_once('=') else { continue };
            match k {
                "FREQ" => freq = v,
                "INTERVAL" => interval = v,
                "BYDAY" => byday = v,
                "BYMONTHDAY" | "WKST" => {}
                "COUNT" => {
                    self.repeat_end = RepeatEnd::After;
                    self.count = v.to_string();
                    continue;
                }
                "UNTIL" => {
                    if let Ok(d) = NaiveDate::parse_from_str(&v[..8.min(v.len())], "%Y%m%d") {
                        self.repeat_end = RepeatEnd::OnDate;
                        self.until = d;
                    }
                    continue;
                }
                _ => simple = false,
            }
            core.push(part);
        }
        let one_day = !byday.contains(',') && (byday.is_empty() || byday == weekday_code(self.start_date));
        self.repeat = match (freq, interval, simple) {
            ("DAILY", "1", true) if byday.is_empty() => Repeat::Daily,
            ("WEEKLY", "1", true) if byday == "MO,TU,WE,TH,FR" => Repeat::Weekdays,
            ("WEEKLY", "1", true) if one_day => Repeat::Weekly,
            ("WEEKLY", "2", true) if one_day => Repeat::Biweekly,
            ("MONTHLY", "1", true) if byday.is_empty() => Repeat::Monthly,
            ("YEARLY", "1", true) if byday.is_empty() => Repeat::Yearly,
            _ => Repeat::Custom,
        };
        self.custom = core.join(";");
    }

    pub fn rrule(&self) -> String {
        let wd = weekday_code(self.start_date);
        let core = match self.repeat {
            Repeat::Never => return String::new(),
            Repeat::Daily => "FREQ=DAILY".to_string(),
            Repeat::Weekdays => "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR".to_string(),
            Repeat::Weekly => format!("FREQ=WEEKLY;BYDAY={wd}"),
            Repeat::Biweekly => format!("FREQ=WEEKLY;INTERVAL=2;BYDAY={wd}"),
            Repeat::Monthly => format!("FREQ=MONTHLY;BYMONTHDAY={}", self.start_date.day()),
            Repeat::Yearly => "FREQ=YEARLY".to_string(),
            Repeat::Custom => self
                .custom
                .trim()
                .trim_start_matches("RRULE:")
                .split(';')
                .filter(|p| !p.starts_with("COUNT=") && !p.starts_with("UNTIL=") && !p.is_empty())
                .collect::<Vec<_>>()
                .join(";"),
        };
        match self.repeat_end {
            RepeatEnd::Never => core,
            RepeatEnd::OnDate => format!("{core};UNTIL={}T235959Z", self.until.format("%Y%m%d")),
            RepeatEnd::After => format!("{core};COUNT={}", self.count.trim().parse::<u32>().unwrap_or(1).max(1)),
        }
    }

    pub fn update(&mut self, msg: EdMsg) {
        match msg {
            EdMsg::Title(s) => self.title = s,
            EdMsg::Location(s) => self.location = s,
            EdMsg::Notes(a) => self.notes.perform(a),
            EdMsg::AllDay(b) => self.all_day = b,
            EdMsg::PickDate(f) => {
                if self.picking == Some(f) {
                    self.picking = None;
                } else {
                    self.picking = Some(f);
                    self.picker_month = match f {
                        DateField::Start => self.start_date,
                        DateField::End => self.end_date,
                        DateField::Until => self.until,
                    };
                }
            }
            EdMsg::PickerNav(n) => {
                self.picker_month = if n < 0 {
                    self.picker_month - chrono::Months::new(1)
                } else {
                    self.picker_month + chrono::Months::new(1)
                }
            }
            EdMsg::Picked(d) => {
                match self.picking {
                    Some(DateField::Start) => {
                        let shift = d - self.start_date;
                        self.start_date = d;
                        self.end_date += shift;
                    }
                    Some(DateField::End) => self.end_date = d,
                    Some(DateField::Until) => self.until = d,
                    None => {}
                }
                self.picking = None;
            }
            EdMsg::StartTime(t) => {
                let len = self.end_time.minutes as i64 - self.start_time.minutes as i64;
                self.start_time = t;
                if self.start_date == self.end_date {
                    let new_end = t.minutes as i64 + len.max(15);
                    if new_end < 24 * 60 {
                        self.end_time.minutes = new_end as u32;
                    } else {
                        self.end_date += Duration::days(1);
                        self.end_time.minutes = (new_end - 24 * 60) as u32;
                    }
                }
            }
            EdMsg::EndTime(t) => self.end_time = t,
            EdMsg::Calendar(c) => self.calendar = Some(c),
            EdMsg::Repeat(r) => {
                if r == Repeat::Custom && self.custom.is_empty() {
                    self.custom = "FREQ=WEEKLY;BYDAY=MO,WE,FR".into();
                }
                self.repeat = r
            }
            EdMsg::RepeatEnd(r) => self.repeat_end = r,
            EdMsg::Count(s) => self.count = s.chars().filter(|c| c.is_ascii_digit()).collect(),
            EdMsg::Custom(s) => self.custom = s,
            EdMsg::ReminderAt(i, r) => {
                if let Some(x) = self.reminders.get_mut(i) {
                    *x = r;
                }
            }
            EdMsg::AddReminder => {
                let next = match self.reminders.last() {
                    None => 15,
                    Some(r) if r.0 < 60 => 60,
                    Some(r) if r.0 < 1440 => 1440,
                    Some(_) => 10080,
                };
                self.reminders.push(Reminder(next));
            }
            EdMsg::RemoveReminder(i) => {
                if i < self.reminders.len() {
                    self.reminders.remove(i);
                }
            }
            EdMsg::Tz(t) => {
                self.tz = t;
                self.tz_open = false;
            }
            EdMsg::ToggleTz => self.tz_open = !self.tz_open,
            EdMsg::Invitees(s) => {
                self.invitees = s;
                self.availability = None;
            }
            EdMsg::ToggleColor => self.color_open = !self.color_open,
            EdMsg::AddMeeting(b) => self.add_meeting = b,
            EdMsg::Quick(s) => self.quick = s,
            EdMsg::QuickApply => self.apply_quick(),
            EdMsg::Color(c) => {
                self.color = c;
                self.color_open = false;
            }
        }
    }

    /// Writes the form into `self.base`. Returns an error message if invalid.
    pub fn apply(&mut self, my_address: &str) -> Result<Event, String> {
        let mut ev = self.base.clone();
        ev.summary = self.title.trim().to_string();
        ev.location = self.location.trim().to_string();
        ev.description = self.notes.text().trim_end().to_string();
        if let Some(c) = &self.calendar {
            ev.calendar_id = c.id;
        } else {
            return Err("Choose a calendar.".into());
        }
        ev.all_day = self.all_day;
        if self.all_day {
            if self.end_date < self.start_date {
                return Err("The end date is before the start date.".into());
            }
            ev.start = utc_midnight(self.start_date);
            ev.end = utc_midnight(self.end_date + Duration::days(1));
        } else {
            let tz: chrono_tz::Tz = crate::ics::resolve_tz(&self.tz).unwrap_or(chrono_tz::UTC);
            let mk = |d: NaiveDate, t: TimeOpt| {
                let nt = NaiveTime::from_hms_opt(t.minutes / 60, t.minutes % 60, 0).unwrap();
                tz.from_local_datetime(&d.and_time(nt))
                    .earliest()
                    .unwrap_or_else(|| tz.from_utc_datetime(&d.and_time(nt)))
                    .with_timezone(&Utc)
            };
            ev.start = mk(self.start_date, self.start_time);
            ev.end = mk(self.end_date, self.end_time);
            if ev.end < ev.start {
                return Err("The event ends before it starts.".into());
            }
            ev.tzid = self.tz.clone();
        }
        if self.only_occurrence.is_none() {
            ev.rrule = self.rrule();
            if ev.rrule.is_empty() {
                ev.exdates.clear();
            } else {
                let probe = crate::recur::instance_starts(&ev, ev.start - Duration::days(1), ev.start + Duration::days(4000));
                if probe.is_empty() && self.repeat == Repeat::Custom {
                    return Err("The custom repeat rule is not valid (example: FREQ=WEEKLY;BYDAY=MO,WE).".into());
                }
            }
        }
        ev.add_meeting = self.add_meeting && ev.meeting_url.is_empty();
        let mut rem: Vec<i64> = self.reminders.iter().map(|r| r.0).filter(|m| *m >= 0).collect();
        rem.sort();
        rem.dedup();
        ev.reminders = rem;
        let emails: Vec<String> = self
            .invitees
            .split([',', ';', ' ', '\n'])
            .map(|s| s.trim().trim_matches(['<', '>']).to_string())
            .filter(|s| s.contains('@'))
            .collect();
        for e in &emails {
            if e.split('@').nth(1).map(|d| !d.contains('.')).unwrap_or(true) {
                return Err(format!("\"{e}\" is not a valid e-mail address."));
            }
        }
        let old = std::mem::take(&mut ev.attendees);
        for e in emails {
            if let Some(a) = old.iter().find(|a| a.email.eq_ignore_ascii_case(&e)) {
                ev.attendees.push(a.clone());
            } else {
                ev.attendees.push(Attendee {
                    email: e,
                    name: String::new(),
                    status: PartStat::NeedsAction,
                });
            }
        }
        if !ev.attendees.is_empty() && ev.organizer.is_empty() && my_address.contains('@') {
            ev.organizer = my_address.to_string();
        }
        Ok(ev)
    }
}

impl Editor {
    pub fn invitee_list(&self) -> Vec<String> {
        self.invitees
            .split([',', ';', ' ', '\n'])
            .map(|s| s.trim().trim_matches(['<', '>']).to_string())
            .filter(|s| s.contains('@'))
            .collect()
    }
}

impl Editor {
    /// Fills the form from the quick-add sentence.
    pub fn apply_quick(&mut self) {
        let q = crate::quickadd::parse(&self.quick, Local::now().date_naive());
        if !q.title.is_empty() {
            self.title = q.title;
        }
        if !q.location.is_empty() {
            self.location = q.location;
        }
        let len = {
            let s = self.start_date.and_hms_opt(self.start_time.minutes / 60, self.start_time.minutes % 60, 0).unwrap();
            let e = self.end_date.and_hms_opt(self.end_time.minutes / 60, self.end_time.minutes % 60, 0).unwrap();
            (e - s).num_minutes().max(15)
        };
        if let Some(d) = q.date {
            let span = self.end_date - self.start_date;
            self.start_date = d;
            self.end_date = d + span;
            self.picker_month = d;
        }
        if q.all_day {
            self.all_day = true;
        }
        let snap = |t: NaiveTime| (t.hour() * 60 + t.minute()) / 15 * 15;
        if let Some(st) = q.start {
            self.all_day = false;
            self.start_time.minutes = snap(st).min(23 * 60 + 45);
            let start = self.start_date.and_time(st);
            let end = match (q.end, q.duration) {
                (Some(e), _) => {
                    let mut end = self.start_date.and_time(e);
                    if end <= start {
                        end += Duration::days(1);
                    }
                    end
                }
                (None, Some(m)) => start + Duration::minutes(m),
                (None, None) => start + Duration::minutes(len),
            };
            self.end_date = end.date();
            self.end_time.minutes = snap(end.time()).min(23 * 60 + 45);
        } else if let Some(m) = q.duration {
            let start = self.start_date.and_hms_opt(self.start_time.minutes / 60, self.start_time.minutes % 60, 0).unwrap();
            let end = start + Duration::minutes(m);
            self.end_date = end.date();
            self.end_time.minutes = snap(end.time()).min(23 * 60 + 45);
        }
        self.quick.clear();
    }
}
