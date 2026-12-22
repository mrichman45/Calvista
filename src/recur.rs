//! Expanding stored events into concrete occurrences.

use crate::ics::resolve_tz;
use crate::model::{local_midnight, Calendar, Dirty, Event, Occurrence, PartStat};
use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use std::collections::HashMap;

/// Repairs common RRULE quirks so the rrule crate accepts them.
fn normalize_rrule(rule: &str) -> String {
    let rule = rule.trim().trim_start_matches("RRULE:");
    rule.split(';')
        .filter(|p| !p.is_empty())
        .map(|part| {
            if let Some(v) = part.strip_prefix("UNTIL=") {
                let v = v.trim();
                if v.len() == 8 {
                    format!("UNTIL={v}T235959Z")
                } else if !v.ends_with('Z') {
                    format!("UNTIL={v}Z")
                } else {
                    part.to_string()
                }
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn same_instance(a: DateTime<Utc>, b: DateTime<Utc>, all_day: bool) -> bool {
    if all_day {
        a.date_naive() == b.date_naive()
    } else {
        (a - b).num_seconds().abs() < 60
    }
}

/// Start instants of an event's instances that overlap [from, to).
pub fn instance_starts(ev: &Event, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<DateTime<Utc>> {
    let dur = ev.end - ev.start;
    let overlaps = |s: DateTime<Utc>| {
        let e = s + dur;
        s < to && (e > from || (dur.is_zero() && s >= from))
    };
    if ev.rrule.is_empty() || ev.recurrence_id.is_some() {
        return if overlaps(ev.start) { vec![ev.start] } else { vec![] };
    }
    let dtstart = if ev.all_day {
        format!("DTSTART:{}", ev.start.format("%Y%m%dT%H%M%SZ"))
    } else if let Some(tz) = (!ev.tzid.is_empty()).then(|| resolve_tz(&ev.tzid)).flatten() {
        format!(
            "DTSTART;TZID={}:{}",
            tz.name(),
            ev.start.with_timezone(&tz).format("%Y%m%dT%H%M%S")
        )
    } else {
        format!("DTSTART:{}", ev.start.format("%Y%m%dT%H%M%SZ"))
    };
    let text = format!("{dtstart}\nRRULE:{}", normalize_rrule(&ev.rrule));
    match text.parse::<rrule::RRuleSet>() {
        Ok(set) => {
            let after = (from - dur - Duration::seconds(1)).with_timezone(&rrule::Tz::UTC);
            let before = to.with_timezone(&rrule::Tz::UTC);
            set.after(after)
                .before(before)
                .all(3000)
                .dates
                .into_iter()
                .map(|d| d.with_timezone(&Utc))
                .filter(|s| overlaps(*s))
                .filter(|s| !ev.exdates.iter().any(|x| same_instance(*x, *s, ev.all_day)))
                .collect()
        }
        Err(_) => {
            if overlaps(ev.start) {
                vec![ev.start]
            } else {
                vec![]
            }
        }
    }
}

pub struct ColorCtx<'a> {
    pub calendars: &'a HashMap<i64, Calendar>,
    pub local_colors: &'a HashMap<String, u32>,
}

impl ColorCtx<'_> {
    pub fn color_of(&self, ev: &Event) -> u32 {
        if let Some(c) = self.local_colors.get(&ev.uid) {
            return *c;
        }
        if let Some(c) = ev.color {
            return c;
        }
        self.calendars.get(&ev.calendar_id).map(|c| c.color).unwrap_or(0x1E88E5)
    }
}

fn to_local(dt: DateTime<Utc>, all_day: bool) -> DateTime<Local> {
    if all_day {
        local_midnight(dt.date_naive())
    } else {
        dt.with_timezone(&Local)
    }
}

/// All visible occurrences overlapping the local date range [from, to] (inclusive).
pub fn occurrences(events: &[Event], ctx: &ColorCtx, from: NaiveDate, to: NaiveDate) -> Vec<Occurrence> {
    let from_utc = local_midnight(from).with_timezone(&Utc) - Duration::days(1);
    let to_utc = local_midnight(to + Duration::days(1)).with_timezone(&Utc) + Duration::days(1);

    let mut overrides: HashMap<(i64, &str), Vec<DateTime<Utc>>> = HashMap::new();
    for e in events {
        if let Some(rid) = e.recurrence_id {
            overrides.entry((e.calendar_id, e.uid.as_str())).or_default().push(rid);
        }
    }

    let mut out = Vec::new();
    for ev in events {
        if ev.dirty == Dirty::Deleted {
            continue;
        }
        let Some(cal) = ctx.calendars.get(&ev.calendar_id) else { continue };
        if !cal.visible {
            continue;
        }
        if ev.cancelled {
            continue;
        }
        let dur = ev.end - ev.start;
        let skip = overrides.get(&(ev.calendar_id, ev.uid.as_str()));
        let color = ctx.color_of(ev);
        for s in instance_starts(ev, from_utc, to_utc) {
            if ev.recurrence_id.is_none() && !ev.rrule.is_empty() {
                if let Some(list) = skip {
                    if list.iter().any(|r| same_instance(*r, s, ev.all_day)) {
                        continue;
                    }
                }
            }
            let start = to_local(s, ev.all_day);
            let end = to_local(s + dur, ev.all_day);
            let occ = Occurrence {
                event_id: ev.id,
                calendar_id: ev.calendar_id,
                start,
                end,
                all_day: ev.all_day,
                title: if ev.summary.is_empty() { "(No title)".into() } else { ev.summary.clone() },
                location: ev.location.clone(),
                color,
                recurring: !ev.rrule.is_empty() || ev.recurrence_id.is_some() || !ev.series_id.is_empty(),
                orig_start: ev.recurrence_id.unwrap_or(s),
                declined: ev.my_status == Some(PartStat::Declined),
            };
            if occ.last_date() >= from && occ.start_date() <= to {
                out.push(occ);
            }
        }
    }
    out.sort_by(|a, b| {
        b.all_day
            .cmp(&a.all_day)
            .then(a.start.cmp(&b.start))
            .then((b.end - b.start).cmp(&(a.end - a.start)))
            .then(a.title.cmp(&b.title))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn weekly_with_exdate_across_dst() {
        let tz: chrono_tz::Tz = "America/New_York".parse().unwrap();
        let start = tz.with_ymd_and_hms(2026, 10, 26, 9, 0, 0).unwrap().with_timezone(&Utc);
        let mut ev = Event::new(1, start, start + Duration::hours(1));
        ev.tzid = "America/New_York".into();
        ev.rrule = "FREQ=WEEKLY;BYDAY=MO;COUNT=4".into();
        ev.exdates.push(tz.with_ymd_and_hms(2026, 11, 2, 9, 0, 0).unwrap().with_timezone(&Utc));
        let from = Utc.with_ymd_and_hms(2026, 10, 1, 0, 0, 0).unwrap();
        let to = Utc.with_ymd_and_hms(2026, 12, 31, 0, 0, 0).unwrap();
        let s = instance_starts(&ev, from, to);
        assert_eq!(s.len(), 3, "{s:?}");
        // After DST ends (Nov 1) 9:00 New York is 14:00 UTC.
        assert_eq!(s[2].format("%H").to_string(), "14");
        assert_eq!(s[0].format("%H").to_string(), "13");
    }

    #[test]
    fn date_until() {
        let start = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let mut ev = Event::new(1, start, start + Duration::days(1));
        ev.all_day = true;
        ev.rrule = "FREQ=DAILY;UNTIL=20260105".into();
        let s = instance_starts(&ev, start - Duration::days(3), start + Duration::days(30));
        assert_eq!(s.len(), 5);
    }
}
