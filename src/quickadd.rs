//! "Quick add": turns a sentence like "Lunch with Sam Friday 1pm at Blue
//! Door" into an event's title, place, date and time. English phrases.

use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Weekday};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Quick {
    pub title: String,
    pub location: String,
    pub date: Option<NaiveDate>,
    pub start: Option<NaiveTime>,
    pub end: Option<NaiveTime>,
    pub duration: Option<i64>,
    pub all_day: bool,
}

fn weekday(w: &str) -> Option<Weekday> {
    Some(match w {
        "mon" | "monday" => Weekday::Mon,
        "tue" | "tues" | "tuesday" => Weekday::Tue,
        "wed" | "weds" | "wednesday" => Weekday::Wed,
        "thu" | "thur" | "thurs" | "thursday" => Weekday::Thu,
        "fri" | "friday" => Weekday::Fri,
        "sat" | "saturday" => Weekday::Sat,
        "sun" | "sunday" => Weekday::Sun,
        _ => return None,
    })
}

fn month(w: &str) -> Option<u32> {
    let m = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let w = w.trim_end_matches('.');
    if w.len() < 3 {
        return None;
    }
    m.iter().position(|p| w.starts_with(p) && (w.len() == 3 || "january february march april may june july august september sept october november december".split(' ').any(|f| f == w))).map(|i| i as u32 + 1)
}

fn day_num(w: &str) -> Option<u32> {
    let d = w.trim_end_matches(|c: char| c.is_alphabetic() || c == ',');
    let n: u32 = d.parse().ok()?;
    (1..=31).contains(&n).then_some(n)
}

/// "1pm", "1:30pm", "13:00", "9", "noon". `loose` accepts a bare number.
fn time(w: &str, loose: bool) -> Option<NaiveTime> {
    let w = w.trim_end_matches(',');
    match w {
        "noon" | "midday" => return NaiveTime::from_hms_opt(12, 0, 0),
        "midnight" => return NaiveTime::from_hms_opt(0, 0, 0),
        _ => {}
    }
    let (num, suffix) = match w.find(|c: char| c.is_alphabetic()) {
        Some(i) => (&w[..i], &w[i..]),
        None => (w, ""),
    };
    let pm = match suffix {
        "pm" | "p" | "p.m." => Some(true),
        "am" | "a" | "a.m." => Some(false),
        "" => None,
        "h" if num.len() <= 2 => None,
        _ => return None,
    };
    let (h, m) = match num.split_once(':').or_else(|| num.split_once('.')) {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None => (num.parse::<u32>().ok()?, 0),
    };
    if pm.is_none() && !num.contains(':') && !loose {
        return None;
    }
    let h = match pm {
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        _ => h,
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

pub fn parse(text: &str, today: NaiveDate) -> Quick {
    let words: Vec<&str> = text.split_whitespace().collect();
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut used = vec![false; words.len()];
    let mut q = Quick::default();
    let n = words.len();
    let mut i = 0;
    while i < n {
        let w = lower[i].trim_end_matches([',', '.']).to_string();
        let next = lower.get(i + 1).map(|s| s.trim_end_matches([',', '.']).to_string()).unwrap_or_default();
        // relative days
        if w == "today" || w == "tonight" {
            q.date = Some(today);
            if w == "tonight" && q.start.is_none() {
                q.start = NaiveTime::from_hms_opt(19, 0, 0);
            }
            used[i] = true;
        } else if w == "tomorrow" || w == "tmrw" || w == "tmr" {
            q.date = Some(today + Duration::days(1));
            used[i] = true;
        } else if w == "in" && next.parse::<i64>().is_ok() && lower.get(i + 2).map(|s| s.starts_with("day") || s.starts_with("week")).unwrap_or(false) {
            let k: i64 = next.parse().unwrap();
            let days = if lower[i + 2].starts_with("week") { k * 7 } else { k };
            q.date = Some(today + Duration::days(days));
            used[i] = true;
            used[i + 1] = true;
            used[i + 2] = true;
            i += 2;
        } else if let Some(wd) = weekday(&w).or_else(|| if w == "next" || w == "this" || w == "on" { weekday(&next) } else { None }) {
            let skip_word = weekday(&w).is_none();
            let is_next = w == "next";
            let mut d = today + Duration::days(1);
            while d.weekday() != wd {
                d += Duration::days(1);
            }
            if wd == today.weekday() && !is_next {
                d = today + Duration::days(7);
            }
            if is_next && (d - today).num_days() < 7 && wd.num_days_from_monday() < today.weekday().num_days_from_monday() + 7 {
                // "next friday" said on a Monday still means this coming Friday in everyday use.
            }
            q.date = Some(d);
            used[i] = true;
            if skip_word {
                used[i + 1] = true;
                i += 1;
            }
        } else if let Some(m) = month(&w) {
            // "Dec 25", "December 25th 2027"
            if let Some(d) = lower.get(i + 1).and_then(|s| day_num(s)) {
                let mut year = today.year();
                let mut consumed = 2;
                if let Some(y) = lower.get(i + 2).and_then(|s| s.trim_end_matches(',').parse::<i32>().ok()).filter(|y| *y > 1900) {
                    year = y;
                    consumed = 3;
                }
                if let Some(mut date) = NaiveDate::from_ymd_opt(year, m, d) {
                    if consumed == 2 && date < today {
                        date = NaiveDate::from_ymd_opt(year + 1, m, d).unwrap_or(date);
                    }
                    q.date = Some(date);
                    for k in 0..consumed {
                        used[i + k] = true;
                    }
                    i += consumed - 1;
                }
            }
        } else if let (Some(d), Some(m)) = (day_num(&w), month(&next)) {
            // "25 Dec"
            if w.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                if let Some(mut date) = NaiveDate::from_ymd_opt(today.year(), m, d) {
                    if date < today {
                        date = NaiveDate::from_ymd_opt(today.year() + 1, m, d).unwrap_or(date);
                    }
                    q.date = Some(date);
                    used[i] = true;
                    used[i + 1] = true;
                    i += 1;
                }
            }
        } else if w.contains('/') || (w.len() == 10 && w.as_bytes().get(4) == Some(&b'-')) {
            // 12/25, 12/25/2027, 2027-12-25
            let date = if w.contains('/') {
                let p: Vec<&str> = w.split('/').collect();
                let (m, d) = (p[0].parse().ok(), p.get(1).and_then(|s| s.parse().ok()));
                let y = p.get(2).and_then(|s| s.parse::<i32>().ok()).map(|y| if y < 100 { 2000 + y } else { y });
                match (m, d) {
                    (Some(m), Some(d)) => NaiveDate::from_ymd_opt(y.unwrap_or(today.year()), m, d).map(|dt| {
                        if y.is_none() && dt < today { NaiveDate::from_ymd_opt(today.year() + 1, m, d).unwrap_or(dt) } else { dt }
                    }),
                    _ => None,
                }
            } else {
                NaiveDate::parse_from_str(&w, "%Y-%m-%d").ok()
            };
            if let Some(d) = date {
                q.date = Some(d);
                used[i] = true;
            }
        } else if w == "all" && next == "day" {
            q.all_day = true;
            used[i] = true;
            used[i + 1] = true;
            i += 1;
        } else if w == "for" && lower.get(i + 1).is_some() {
            // "for 2 hours", "for 30 min", "for 1h", "for 90m"
            let a = &lower[i + 1];
            let unit = lower.get(i + 2).map(|s| s.as_str()).unwrap_or("");
            let (num, inline_unit): (String, String) = (a.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect(), a.chars().filter(|c| c.is_alphabetic()).collect());
            if let Ok(v) = num.parse::<f64>() {
                let u = if inline_unit.is_empty() { unit.to_string() } else { inline_unit.clone() };
                let mins = if u.starts_with('h') { Some((v * 60.0) as i64) } else if u.starts_with('m') { Some(v as i64) } else { None };
                if let Some(m) = mins {
                    q.duration = Some(m);
                    used[i] = true;
                    used[i + 1] = true;
                    if inline_unit.is_empty() {
                        used[i + 2] = true;
                        i += 1;
                    }
                    i += 1;
                }
            }
        } else if let Some((a, b)) = w.split_once('-').filter(|(a, b)| !a.is_empty() && !b.is_empty()) {
            // "1-2pm", "10:30-11:15", "9am-5pm"
            let end = time(b, true);
            let mut start = time(a, true);
            if let (Some(s), Some(e)) = (start, end) {
                if !a.contains(|c: char| c.is_alphabetic()) && b.ends_with("pm") && s.hour() < 12 && s.hour() + 12 <= e.hour() {
                    start = NaiveTime::from_hms_opt(s.hour() + 12, s.minute(), 0);
                }
                if a.contains(|c: char| c.is_ascii_digit()) {
                    q.start = start;
                    q.end = end;
                    used[i] = true;
                }
            }
        } else if (w == "at" || w == "from" || w == "@") && time(&next, true).is_some() && (time(&next, false).is_some() || next.chars().all(|c| c.is_ascii_digit() || c == ':')) {
            q.start = time(&next, true);
            used[i] = true;
            used[i + 1] = true;
            i += 1;
        } else if (w == "to" || w == "until" || w == "till" || w == "-") && q.start.is_some() && time(&next, true).is_some() {
            let mut e = time(&next, true).unwrap();
            let s = q.start.unwrap();
            if e < s && e.hour() < 12 && !next.contains("am") {
                e = NaiveTime::from_hms_opt(e.hour() + 12, e.minute(), 0).unwrap_or(e);
            }
            q.end = Some(e);
            used[i] = true;
            used[i + 1] = true;
            i += 1;
        } else if let Some(t) = time(&w, false) {
            q.start = Some(t);
            used[i] = true;
        }
        i += 1;
    }
    // Place: whatever follows "at" or "@" among the words left over.
    let rest: Vec<usize> = (0..n).filter(|k| !used[*k]).collect();
    let mut title_idx = rest.clone();
    if let Some(pos) = rest.iter().rposition(|k| lower[*k] == "at" || lower[*k] == "@") {
        if pos + 1 < rest.len() {
            q.location = rest[pos + 1..].iter().map(|k| words[*k]).collect::<Vec<_>>().join(" ");
            title_idx = rest[..pos].to_vec();
        }
    }
    // Drop dangling joining words left between the pieces.
    while title_idx.last().map(|k| ["on", "at", "from", "to", "in", "for", "-", "@", ","].contains(&lower[*k].as_str())).unwrap_or(false) {
        title_idx.pop();
    }
    q.title = title_idx.iter().map(|k| words[*k]).collect::<Vec<_>>().join(" ").trim_end_matches([',', '.']).to_string();
    q.location = q.location.trim_end_matches([',', '.']).to_string();
    q
}

use chrono::Timelike;

#[cfg(test)]
mod tests {
    use super::*;
    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn t(h: u32, m: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, m, 0)
    }
    const TODAY: (i32, u32, u32) = (2026, 12, 21); // a Monday

    #[test]
    fn sentences() {
        let today = d(TODAY.0, TODAY.1, TODAY.2);
        let q = parse("Lunch with Sam Friday 1pm at Blue Door Cafe", today);
        assert_eq!(q.title, "Lunch with Sam");
        assert_eq!(q.date, Some(d(2026, 12, 25)));
        assert_eq!(q.start, t(13, 0));
        assert_eq!(q.location, "Blue Door Cafe");

        let q = parse("Dentist tomorrow at 3:30pm", today);
        assert_eq!((q.title.as_str(), q.date, q.start), ("Dentist", Some(d(2026, 12, 22)), t(15, 30)));

        let q = parse("Hearing Jan 12 10am-11:30am Room 4", today);
        assert_eq!(q.date, Some(d(2027, 1, 12)));
        assert_eq!((q.start, q.end), (t(10, 0), t(11, 30)));
        assert_eq!(q.title, "Hearing Room 4");

        let q = parse("Team call 2-3pm next Wednesday", today);
        assert_eq!((q.start, q.end, q.date), (t(14, 0), t(15, 0), Some(d(2026, 12, 23))));

        let q = parse("Ski trip 12/28 all day", today);
        assert!(q.all_day);
        assert_eq!(q.date, Some(d(2026, 12, 28)));

        let q = parse("Workshop on 3/4 from 9 to 5 for nothing", today);
        assert_eq!((q.start, q.end), (t(9, 0), t(17, 0)));

        let q = parse("Gym tonight for 90 min", today);
        assert_eq!((q.date, q.start, q.duration), (Some(today), t(19, 0), Some(90)));

        let q = parse("Pay rent", today);
        assert_eq!((q.title.as_str(), q.date, q.start), ("Pay rent", None, None));
    }
}
