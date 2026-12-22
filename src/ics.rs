//! Minimal iCalendar (RFC 5545) reader/writer for VEVENTs.

use crate::model::{utc_midnight, Attendee, Event, PartStat};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};

#[derive(Debug, Clone)]
pub struct Prop {
    pub name: String,
    pub params: Vec<(String, String)>,
    pub value: String,
}

impl Prop {
    pub fn param(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

pub fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if (line.starts_with(' ') || line.starts_with('\t')) && !out.is_empty() {
            out.last_mut().unwrap().push_str(&line[1..]);
        } else if !line.is_empty() {
            out.push(line.to_string());
        }
    }
    out
}

pub fn parse_prop(line: &str) -> Option<Prop> {
    // Find the first ':' that is not inside a quoted parameter value.
    let mut in_quote = false;
    let mut split = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quote = !in_quote,
            ':' if !in_quote => {
                split = Some(i);
                break;
            }
            _ => {}
        }
    }
    let i = split?;
    let (head, value) = (&line[..i], &line[i + 1..]);
    let mut parts = Vec::new();
    let mut cur = String::new();
    in_quote = false;
    for c in head.chars() {
        match c {
            '"' => in_quote = !in_quote,
            ';' if !in_quote => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    parts.push(cur);
    let name = parts.remove(0).to_ascii_uppercase();
    let params = parts
        .into_iter()
        .filter_map(|p| {
            let (k, v) = p.split_once('=')?;
            Some((k.to_ascii_uppercase(), v.to_string()))
        })
        .collect();
    Some(Prop {
        name,
        params,
        value: value.to_string(),
    })
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace('\n', "\\n")
}

/// Map a TZID (IANA, Mozilla-prefixed or Windows name) to a chrono-tz zone.
pub fn resolve_tz(tzid: &str) -> Option<chrono_tz::Tz> {
    let t = tzid.trim().trim_matches('"');
    if let Ok(tz) = t.parse::<chrono_tz::Tz>() {
        return Some(tz);
    }
    // "/mozilla.org/20050126_1/America/New_York" and similar
    let segs: Vec<&str> = t.split('/').filter(|s| !s.is_empty()).collect();
    for n in [3usize, 2, 1] {
        if segs.len() >= n {
            if let Ok(tz) = segs[segs.len() - n..].join("/").parse::<chrono_tz::Tz>() {
                return Some(tz);
            }
        }
    }
    let win = match t {
        "Eastern Standard Time" | "US Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "US Mountain Standard Time" => "America/Phoenix",
        "Pacific Standard Time" => "America/Los_Angeles",
        "Alaskan Standard Time" => "America/Anchorage",
        "Hawaiian Standard Time" => "Pacific/Honolulu",
        "Atlantic Standard Time" => "America/Halifax",
        "GMT Standard Time" => "Europe/London",
        "Greenwich Standard Time" => "Atlantic/Reykjavik",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Romance Standard Time" => "Europe/Paris",
        "Central Europe Standard Time" => "Europe/Budapest",
        "Central European Standard Time" => "Europe/Warsaw",
        "E. Europe Standard Time" => "Europe/Chisinau",
        "FLE Standard Time" => "Europe/Kiev",
        "GTB Standard Time" => "Europe/Bucharest",
        "Russian Standard Time" => "Europe/Moscow",
        "India Standard Time" => "Asia/Kolkata",
        "China Standard Time" => "Asia/Shanghai",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "Korea Standard Time" => "Asia/Seoul",
        "Singapore Standard Time" => "Asia/Singapore",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "E. South America Standard Time" => "America/Sao_Paulo",
        "UTC" | "Coordinated Universal Time" => "UTC",
        _ => return None,
    };
    win.parse().ok()
}

/// Parse a DATE or DATE-TIME value. Returns (utc instant, is_date, tzid).
pub fn parse_dt_value(value: &str, tzid: Option<&str>, is_date: bool) -> Option<(DateTime<Utc>, bool, String)> {
    let v = value.trim();
    if is_date || v.len() == 8 {
        let d = NaiveDate::parse_from_str(&v[..8.min(v.len())], "%Y%m%d").ok()?;
        return Some((utc_midnight(d), true, String::new()));
    }
    if let Some(stripped) = v.strip_suffix('Z') {
        let ndt = NaiveDateTime::parse_from_str(stripped, "%Y%m%dT%H%M%S").ok()?;
        return Some((Utc.from_utc_datetime(&ndt), false, String::new()));
    }
    let ndt = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S").ok()?;
    if let Some(tz) = tzid.and_then(resolve_tz) {
        let dt = tz
            .from_local_datetime(&ndt)
            .earliest()
            .unwrap_or_else(|| tz.from_utc_datetime(&ndt));
        return Some((dt.with_timezone(&Utc), false, tz.name().to_string()));
    }
    // Floating time: interpret in the local zone.
    let dt = Local
        .from_local_datetime(&ndt)
        .earliest()
        .unwrap_or_else(|| Local.from_utc_datetime(&ndt));
    Some((dt.with_timezone(&Utc), false, String::new()))
}

pub fn parse_dt(p: &Prop) -> Option<(DateTime<Utc>, bool, String)> {
    let is_date = p.param("VALUE").map(|v| v.eq_ignore_ascii_case("DATE")).unwrap_or(false);
    parse_dt_value(&p.value, p.param("TZID"), is_date)
}

/// Parse an iCalendar duration like "-PT15M", "P1D", "P1W", "PT1H30M".
pub fn parse_duration(s: &str) -> Option<Duration> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let s = s.strip_prefix('P')?;
    let mut total = 0i64;
    let mut num = String::new();
    let mut in_time = false;
    for c in s.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' => num.push(c),
            _ => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += match (c, in_time) {
                    ('W', _) => n * 7 * 86400,
                    ('D', _) => n * 86400,
                    ('H', true) => n * 3600,
                    ('M', true) => n * 60,
                    ('S', true) => n,
                    _ => return None,
                };
            }
        }
    }
    Some(Duration::seconds(if neg { -total } else { total }))
}

fn mailto(v: &str) -> String {
    let v = v.trim();
    let lower = v.to_ascii_lowercase();
    if lower.starts_with("mailto:") {
        v[7..].to_string()
    } else {
        v.to_string()
    }
}

/// Parse every VEVENT in a VCALENDAR text.
pub fn parse(text: &str) -> Vec<Event> {
    let mut out = Vec::new();
    let mut cur: Option<(Event, Option<Duration>, bool)> = None;
    let mut depth_alarm = false;
    let mut other_depth = 0usize;
    for line in unfold(text) {
        let Some(p) = parse_prop(&line) else { continue };
        match (p.name.as_str(), p.value.to_ascii_uppercase().as_str()) {
            ("BEGIN", "VEVENT") if cur.is_none() => {
                let now = Utc::now();
                let mut ev = Event::new(0, now, now);
                ev.uid.clear();
                cur = Some((ev, None, false));
                continue;
            }
            ("END", "VEVENT") => {
                if let Some((mut ev, dur, has_end)) = cur.take() {
                    if !has_end {
                        ev.end = match dur {
                            Some(d) => ev.start + d,
                            None if ev.all_day => ev.start + Duration::days(1),
                            None => ev.start,
                        };
                    }
                    if ev.end < ev.start {
                        ev.end = ev.start;
                    }
                    if ev.all_day && ev.end == ev.start {
                        ev.end = ev.start + Duration::days(1);
                    }
                    if ev.uid.is_empty() {
                        ev.uid = format!("{}@calvista", uuid::Uuid::new_v4());
                    }
                    out.push(ev);
                }
                continue;
            }
            ("BEGIN", "VALARM") if cur.is_some() => {
                depth_alarm = true;
                continue;
            }
            ("END", "VALARM") => {
                depth_alarm = false;
                continue;
            }
            ("BEGIN", _) if cur.is_some() => {
                other_depth += 1;
                continue;
            }
            ("END", _) if other_depth > 0 => {
                other_depth -= 1;
                continue;
            }
            _ => {}
        }
        let Some((ev, dur, has_end)) = cur.as_mut() else { continue };
        if other_depth > 0 {
            continue;
        }
        if depth_alarm {
            if p.name == "TRIGGER" && p.param("VALUE").map(|v| v != "DATE-TIME").unwrap_or(true) {
                if p.param("RELATED").map(|r| r.eq_ignore_ascii_case("END")).unwrap_or(false) {
                    continue;
                }
                if let Some(d) = parse_duration(&p.value) {
                    let mins = (-d.num_minutes()).max(0);
                    if !ev.reminders.contains(&mins) {
                        ev.reminders.push(mins);
                    }
                }
            }
            continue;
        }
        match p.name.as_str() {
            "UID" => ev.uid = p.value.clone(),
            "SUMMARY" => ev.summary = unescape(&p.value),
            "LOCATION" => ev.location = unescape(&p.value),
            "DESCRIPTION" => ev.description = unescape(&p.value),
            "DTSTART" => {
                if let Some((dt, is_date, tz)) = parse_dt(&p) {
                    ev.start = dt;
                    ev.all_day = is_date;
                    ev.tzid = tz;
                }
            }
            "DTEND" => {
                if let Some((dt, _, _)) = parse_dt(&p) {
                    ev.end = dt;
                    *has_end = true;
                }
            }
            "DURATION" => *dur = parse_duration(&p.value),
            "RRULE" => ev.rrule = p.value.clone(),
            "EXDATE" => {
                let is_date = p.param("VALUE").map(|v| v.eq_ignore_ascii_case("DATE")).unwrap_or(false);
                for v in p.value.split(',') {
                    if let Some((dt, _, _)) = parse_dt_value(v, p.param("TZID"), is_date) {
                        ev.exdates.push(dt);
                    }
                }
            }
            "RECURRENCE-ID" => {
                if let Some((dt, _, _)) = parse_dt(&p) {
                    ev.recurrence_id = Some(dt);
                }
            }
            "STATUS" => ev.cancelled = p.value.eq_ignore_ascii_case("CANCELLED"),
            "ORGANIZER" => ev.organizer = mailto(&p.value),
            "ATTENDEE" => ev.attendees.push(Attendee {
                email: mailto(&p.value),
                name: p.param("CN").unwrap_or("").trim_matches('"').to_string(),
                status: PartStat::from_ical(p.param("PARTSTAT").unwrap_or("NEEDS-ACTION")),
            }),
            "COLOR" => ev.color = parse_css_color(&p.value),
            "CONFERENCE" | "X-GOOGLE-CONFERENCE" | "X-MICROSOFT-SKYPETEAMSMEETINGURL" => {
                if ev.meeting_url.is_empty() && p.value.starts_with("https://") {
                    ev.meeting_url = p.value.clone();
                }
            }
            _ => {}
        }
    }
    out
}

pub fn parse_css_color(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        if h.len() == 6 {
            return u32::from_str_radix(h, 16).ok();
        }
        if h.len() == 8 {
            return u32::from_str_radix(&h[..6], 16).ok();
        }
    }
    let named = match s.to_ascii_lowercase().as_str() {
        "red" => 0xE53935,
        "orange" => 0xFB8C00,
        "yellow" => 0xFDD835,
        "green" => 0x43A047,
        "blue" => 0x1E88E5,
        "purple" => 0x8E24AA,
        "pink" => 0xD81B60,
        "brown" => 0x6D4C41,
        "gray" | "grey" => 0x757575,
        "teal" => 0x00897B,
        _ => return None,
    };
    Some(named)
}

pub fn fold(line: &str, out: &mut String) {
    let bytes = line.as_bytes();
    if bytes.len() <= 75 {
        out.push_str(line);
        out.push_str("\r\n");
        return;
    }
    let mut start = 0;
    let mut first = true;
    while start < line.len() {
        let limit = if first { 75 } else { 74 };
        let mut end = (start + limit).min(line.len());
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        if !first {
            out.push(' ');
        }
        out.push_str(&line[start..end]);
        out.push_str("\r\n");
        start = end;
        first = false;
    }
}

pub fn is_utc_name(n: &str) -> bool {
    matches!(
        n,
        "UTC" | "Etc/UTC" | "Etc/UCT" | "UCT" | "GMT" | "Etc/GMT" | "Etc/GMT0" | "Etc/GMT+0" | "Etc/GMT-0" | "Etc/Greenwich" | "Etc/Universal" | "Etc/Zulu" | "Universal" | "Zulu" | "Greenwich"
    )
}

pub fn fmt_dt(name: &str, dt: DateTime<Utc>, all_day: bool, tzid: &str) -> String {
    if all_day {
        return format!("{name};VALUE=DATE:{}", dt.format("%Y%m%d"));
    }
    if let Some(tz) = (!tzid.is_empty()).then(|| resolve_tz(tzid)).flatten() {
        if !is_utc_name(tz.name()) {
            return format!(
                "{name};TZID={}:{}",
                tz.name(),
                dt.with_timezone(&tz).format("%Y%m%dT%H%M%S")
            );
        }
    }
    format!("{name}:{}", dt.format("%Y%m%dT%H%M%SZ"))
}

fn write_event(ev: &Event, out: &mut String) {
    fold("BEGIN:VEVENT", out);
    fold(&format!("UID:{}", ev.uid), out);
    fold(&format!("DTSTAMP:{}", Utc::now().format("%Y%m%dT%H%M%SZ")), out);
    if let Some(rid) = ev.recurrence_id {
        fold(&fmt_dt("RECURRENCE-ID", rid, ev.all_day, &ev.tzid), out);
    }
    fold(&fmt_dt("DTSTART", ev.start, ev.all_day, &ev.tzid), out);
    fold(&fmt_dt("DTEND", ev.end, ev.all_day, &ev.tzid), out);
    fold(&format!("SUMMARY:{}", escape(&ev.summary)), out);
    if !ev.location.is_empty() {
        fold(&format!("LOCATION:{}", escape(&ev.location)), out);
    }
    if !ev.description.is_empty() {
        fold(&format!("DESCRIPTION:{}", escape(&ev.description)), out);
    }
    if !ev.rrule.is_empty() && ev.recurrence_id.is_none() {
        fold(&format!("RRULE:{}", ev.rrule.trim_start_matches("RRULE:")), out);
        for ex in &ev.exdates {
            fold(&fmt_dt("EXDATE", *ex, ev.all_day, &ev.tzid), out);
        }
    }
    if ev.cancelled {
        fold("STATUS:CANCELLED", out);
    }
    if let Some(c) = ev.color {
        fold(&format!("COLOR:#{:06x}", c), out);
    }
    if !ev.meeting_url.is_empty() {
        fold(&format!("CONFERENCE;VALUE=URI;FEATURE=VIDEO:{}", ev.meeting_url), out);
    }
    if !ev.organizer.is_empty() {
        fold(&format!("ORGANIZER:mailto:{}", ev.organizer), out);
    }
    for a in &ev.attendees {
        let cn = if a.name.is_empty() {
            String::new()
        } else {
            format!(";CN=\"{}\"", a.name.replace('"', ""))
        };
        fold(
            &format!(
                "ATTENDEE{cn};ROLE=REQ-PARTICIPANT;PARTSTAT={};RSVP=TRUE:mailto:{}",
                a.status.ical(),
                a.email
            ),
            out,
        );
    }
    for m in &ev.reminders {
        fold("BEGIN:VALARM", out);
        fold("ACTION:DISPLAY", out);
        fold(&format!("DESCRIPTION:{}", escape(&ev.summary)), out);
        fold(&format!("TRIGGER:-PT{}M", m), out);
        fold("END:VALARM", out);
    }
    fold("END:VEVENT", out);
}

/// Serialize a series (master + exceptions) into one VCALENDAR object.
pub fn serialize(events: &[&Event]) -> String {
    let mut out = String::new();
    fold("BEGIN:VCALENDAR", &mut out);
    fold("VERSION:2.0", &mut out);
    fold("PRODID:-//Calvista//Calvista 1.0//EN", &mut out);
    fold("CALSCALE:GREGORIAN", &mut out);
    for ev in events {
        write_event(ev, &mut out);
    }
    fold("END:VCALENDAR", &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let src = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:abc\r\nDTSTART;TZID=America/New_York:20261221T090000\r\nDTEND;TZID=America/New_York:20261221T100000\r\nSUMMARY:Stand\\, up\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nEXDATE;TZID=America/New_York:20261228T090000\r\nATTENDEE;CN=\"Bob\";PARTSTAT=ACCEPTED:mailto:bob@x.com\r\nBEGIN:VALARM\r\nTRIGGER:-PT15M\r\nACTION:DISPLAY\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(src);
        assert_eq!(evs.len(), 1);
        let e = &evs[0];
        assert_eq!(e.summary, "Stand, up");
        assert_eq!(e.start.format("%H").to_string(), "14");
        assert_eq!(e.tzid, "America/New_York");
        assert_eq!(e.reminders, vec![15]);
        assert_eq!(e.exdates.len(), 1);
        assert_eq!(e.attendees[0].status, PartStat::Accepted);
        let out = serialize(&[e]);
        let again = parse(&out);
        assert_eq!(again[0].start, e.start);
        assert_eq!(again[0].rrule, e.rrule);
        assert_eq!(again[0].summary, e.summary);
    }

    #[test]
    fn birthdays() {
        let v = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Sam Lee\r\nBDAY:1990-04-12\r\nEND:VCARD\r\nBEGIN:VCARD\r\nN:Ruiz;Ana;;;\r\nitem1.BDAY:--0705\r\nEND:VCARD\r\nBEGIN:VCARD\r\nFN:No Date\r\nEND:VCARD\r\n";
        let b = vcard_birthdays(v);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0], ("Sam Lee".to_string(), NaiveDate::from_ymd_opt(1990, 4, 12).unwrap()));
        assert_eq!(b[1].0, "Ana Ruiz");
        assert_eq!(b[1].1.format("%m-%d").to_string(), "07-05");
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("-PT15M").unwrap().num_minutes(), -15);
        assert_eq!(parse_duration("P1DT2H").unwrap().num_hours(), 26);
    }
}

// ---------------------------------------------------------------- VTODO

pub fn parse_todos(text: &str) -> Vec<crate::model::Task> {
    let mut out = Vec::new();
    let mut cur: Option<crate::model::Task> = None;
    let mut depth = 0usize;
    for line in unfold(text) {
        let Some(p) = parse_prop(&line) else { continue };
        let v = p.value.to_ascii_uppercase();
        match (p.name.as_str(), v.as_str()) {
            ("BEGIN", "VTODO") if cur.is_none() => {
                let mut t = crate::model::Task::new(0, "");
                t.uid.clear();
                cur = Some(t);
                continue;
            }
            ("END", "VTODO") => {
                if let Some(mut t) = cur.take() {
                    if t.uid.is_empty() {
                        t.uid = format!("{}@calvista", uuid::Uuid::new_v4());
                    }
                    out.push(t);
                }
                continue;
            }
            ("BEGIN", _) if cur.is_some() => {
                depth += 1;
                continue;
            }
            ("END", _) if depth > 0 => {
                depth -= 1;
                continue;
            }
            _ => {}
        }
        let Some(t) = cur.as_mut() else { continue };
        if depth > 0 {
            continue;
        }
        match p.name.as_str() {
            "UID" => t.uid = p.value.clone(),
            "SUMMARY" => t.title = unescape(&p.value),
            "DESCRIPTION" => t.notes = unescape(&p.value),
            "DUE" => {
                if let Some((dt, is_date, _)) = parse_dt(&p) {
                    t.due = Some(if is_date { dt.date_naive() } else { dt.with_timezone(&Local).date_naive() });
                }
            }
            "STATUS" => t.done = v == "COMPLETED",
            "COMPLETED" => {
                if let Some((dt, _, _)) = parse_dt(&p) {
                    t.completed = Some(dt);
                    t.done = true;
                }
            }
            _ => {}
        }
    }
    out
}

pub fn serialize_todo(t: &crate::model::Task) -> String {
    let mut out = String::new();
    fold("BEGIN:VCALENDAR", &mut out);
    fold("VERSION:2.0", &mut out);
    fold("PRODID:-//Calvista//Calvista 1.0//EN", &mut out);
    fold("BEGIN:VTODO", &mut out);
    fold(&format!("UID:{}", t.uid), &mut out);
    fold(&format!("DTSTAMP:{}", Utc::now().format("%Y%m%dT%H%M%SZ")), &mut out);
    fold(&format!("SUMMARY:{}", escape(&t.title)), &mut out);
    if !t.notes.is_empty() {
        fold(&format!("DESCRIPTION:{}", escape(&t.notes)), &mut out);
    }
    if let Some(d) = t.due {
        fold(&format!("DUE;VALUE=DATE:{}", d.format("%Y%m%d")), &mut out);
    }
    if t.done {
        fold("STATUS:COMPLETED", &mut out);
        fold("PERCENT-COMPLETE:100", &mut out);
        let c = t.completed.unwrap_or_else(Utc::now);
        fold(&format!("COMPLETED:{}", c.format("%Y%m%dT%H%M%SZ")), &mut out);
    } else {
        fold("STATUS:NEEDS-ACTION", &mut out);
    }
    fold("END:VTODO", &mut out);
    fold("END:VCALENDAR", &mut out);
    out
}

// ---------------------------------------------------------------- vCard birthdays

/// (name, birthday) pairs from a contacts export (.vcf). Year-less birthdays
/// ("--MM-DD") get the year 2000.
pub fn vcard_birthdays(text: &str) -> Vec<(String, NaiveDate)> {
    let mut out = Vec::new();
    let mut name = String::new();
    let mut bday: Option<NaiveDate> = None;
    for line in unfold(text) {
        let Some(p) = parse_prop(&line) else { continue };
        let name_upper = p.name.rsplit('.').next().unwrap_or(&p.name).to_string();
        match (name_upper.as_str(), p.value.to_ascii_uppercase().as_str()) {
            ("BEGIN", "VCARD") => {
                name.clear();
                bday = None;
            }
            ("END", "VCARD") => {
                if let (false, Some(b)) = (name.trim().is_empty(), bday) {
                    out.push((name.trim().to_string(), b));
                }
            }
            ("FN", _) => name = unescape(&p.value),
            ("N", _) if name.is_empty() => {
                let parts: Vec<&str> = p.value.split(';').collect();
                name = format!("{} {}", parts.get(1).unwrap_or(&""), parts.first().unwrap_or(&"")).trim().to_string();
            }
            ("BDAY", _) => {
                let v = p.value.trim();
                let v = v.split('T').next().unwrap_or(v);
                bday = if let Some(md) = v.strip_prefix("--") {
                    let md = md.replace('-', "");
                    NaiveDate::parse_from_str(&format!("2000{md}"), "%Y%m%d").ok()
                } else {
                    NaiveDate::parse_from_str(v, "%Y-%m-%d")
                        .or_else(|_| NaiveDate::parse_from_str(v, "%Y%m%d"))
                        .ok()
                };
            }
            _ => {}
        }
    }
    out
}
