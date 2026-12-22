//! Printable page of the current view, opened in the web browser's print dialog.

use crate::i18n::LFormat;
use crate::app::{weekday_offset, App, ViewMode};
use crate::model::Occurrence;
use chrono::{Datelike, Duration, NaiveDate};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn hex(c: u32) -> String {
    format!("#{:06x}", c)
}

fn item(app: &App, o: &Occurrence) -> String {
    let when = if o.all_day {
        String::new()
    } else {
        format!("<b>{}</b> ", app.fmt_time(o.start))
    };
    format!(
        "<div class=ev style='border-color:{}'>{}{}</div>",
        hex(o.color),
        when,
        esc(&o.title)
    )
}

pub fn html(app: &App) -> String {
    let (a, b) = app.range();
    let occ = app.occurrences_between(a, b);
    let title = match app.view {
        ViewMode::Month => app.cursor.lformat("%B %Y").to_string(),
        ViewMode::Year => app.cursor.format("%Y").to_string(),
        _ if a == b => a.lformat("%A, %B %-d, %Y").to_string(),
        _ => format!("{} – {}", a.lformat("%B %-d"), b.lformat("%B %-d, %Y")),
    };
    let mut body = String::new();
    if app.view == ViewMode::Month {
        body.push_str("<table class=month><tr>");
        let first = app.cursor.with_day(1).unwrap();
        let start = first - Duration::days(weekday_offset(first, app.settings.first_day));
        for i in 0..7 {
            body.push_str(&format!("<th>{}</th>", (start + Duration::days(i)).lformat("%A")));
        }
        body.push_str("</tr>");
        for w in 0..6 {
            body.push_str("<tr>");
            for i in 0..7 {
                let d = start + Duration::days(w * 7 + i);
                let other = if d.month() != first.month() { " class=other" } else { "" };
                body.push_str(&format!("<td{other}><div class=num>{}</div>", d.day()));
                for o in occ.iter().filter(|o| o.covers(d)) {
                    body.push_str(&item(app, o));
                }
                body.push_str("</td>");
            }
            body.push_str("</tr>");
        }
        body.push_str("</table>");
    } else {
        let mut d: NaiveDate = a;
        while d <= b {
            let items: Vec<&Occurrence> = occ.iter().filter(|o| o.covers(d)).collect();
            if !items.is_empty() {
                body.push_str(&format!("<h2>{}</h2><table class=list>", d.lformat("%A, %B %-d, %Y")));
                for o in items {
                    let when = if o.all_day {
                        "All day".to_string()
                    } else {
                        format!("{} – {}", app.fmt_time(o.start), app.fmt_time(o.end))
                    };
                    let cal = app.cal_map.get(&o.calendar_id).map(|c| c.name.clone()).unwrap_or_default();
                    body.push_str(&format!(
                        "<tr><td class=bar style='background:{}'></td><td class=when>{}</td><td><b>{}</b><br><small>{}{}</small></td></tr>",
                        hex(o.color),
                        when,
                        esc(&o.title),
                        if o.location.is_empty() { String::new() } else { format!("{} · ", esc(&o.location)) },
                        esc(&cal)
                    ));
                }
                body.push_str("</table>");
            }
            d += Duration::days(1);
        }
    }
    format!(
        r#"<!doctype html><html><head><meta charset=utf-8><title>{t}</title><style>
body{{font-family:system-ui,sans-serif;margin:24px;color:#111}} h1{{font-size:22px;margin:0 0 12px}}
h2{{font-size:15px;margin:18px 0 6px;border-bottom:1px solid #ccc;padding-bottom:3px}}
table.month{{width:100%;border-collapse:collapse;table-layout:fixed}}
table.month th{{font-size:12px;color:#555;padding:4px}} table.month td{{border:1px solid #bbb;height:95px;vertical-align:top;padding:3px;font-size:11px}}
td.other{{background:#f4f4f4;color:#888}} .num{{font-weight:600;margin-bottom:2px}}
.ev{{border-left:3px solid;padding-left:3px;margin:1px 0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}}
table.list{{border-collapse:collapse;width:100%}} table.list td{{padding:4px 6px;font-size:13px;vertical-align:top}}
td.bar{{width:4px;padding:0}} td.when{{width:130px;color:#444}}
@media print{{body{{margin:0}} @page{{size:{orient};margin:12mm}}}}
</style></head><body><h1>{t}</h1>{body}<script>window.onload=()=>setTimeout(()=>window.print(),300)</script></body></html>"#,
        t = esc(&title),
        orient = if app.view == ViewMode::Month { "landscape" } else { "portrait" },
        body = body
    )
}

pub fn open(app: &App) -> Result<(), String> {
    let dir = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("calvista");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("print.html");
    std::fs::write(&path, html(app)).map_err(|e| e.to_string())?;
    open::that_detached(&path).map_err(|e| e.to_string())
}
