use super::editor::{DateField, EdMsg, Editor, Reminder, Repeat, RepeatEnd};
#[allow(unused_imports)]
use crate::i18n::{t as tr, LFormat};
use super::style;
use super::views::{iso_week, mini_month, muted_sym, muted_text, Mini};
use crate::app::*;
use crate::model::{AccountKind, PartStat};
use crate::settings::{FirstDay, ThemeMode};
use chrono::Local;
use iced::alignment::Horizontal;
use iced::widget::{
    button, column, container, horizontal_rule, horizontal_space, pick_list, row, scrollable, slider, text,
    text_editor, text_input, toggler, Column, Row, Space,
};
use iced::{Alignment, Element, Fill, Length, Theme};

fn card<'a>(content: impl Into<Element<'a, Message>>, width: f32) -> Element<'a, Message> {
    container(content).padding(22).width(width).max_height(760).style(style::card).into()
}

fn label<'a>(s: &'a str) -> Element<'a, Message> {
    muted_text(s, 13).width(110).into()
}

fn field_row<'a>(name: &'a str, w: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![label(name), w.into()].spacing(10).align_y(Alignment::Center).into()
}

pub fn view<'a>(app: &'a App, m: &'a Modal) -> Element<'a, Message> {
    match m {
        Modal::Details(d) => details(app, d),
        Modal::Editor(ed) => editor(app, ed),
        Modal::ColorPicker(t) => color_picker(app, *t),
        Modal::Settings(tab) => settings(app, *tab),
        Modal::AddAccount(a) => add_account(a),
        Modal::CalForm(f) => cal_form(app, f),
        Modal::TaskEdit(te) => task_edit(app, te),
    }
}

fn task_edit<'a>(app: &'a App, te: &'a TaskEdit) -> Element<'a, Message> {
    let due_label = te.due.map(|d| d.lformat("%a, %b %-d, %Y").to_string()).unwrap_or_else(|| tr("No due date").into());
    let mut due_row = row![button(text(due_label).size(14))
        .on_press(Message::TaskEd(TaskMsg::TogglePicker))
        .padding([6, 12])
        .style(if te.picking { button::primary } else { button::secondary })]
    .spacing(8)
    .align_y(Alignment::Center);
    if te.due.is_some() {
        due_row = due_row.push(button(text(tr("Clear")).size(13)).on_press(Message::TaskEd(TaskMsg::Due(None))).style(button::text));
    }
    let mut col = column![
        text(tr("Task")).size(20),
        text_input(tr("Title"), &te.title).on_input(|s| Message::TaskEd(TaskMsg::Title(s))).on_submit(Message::TaskSave).padding(10).size(17),
        field_row(tr("Due"), due_row),
    ]
    .spacing(12);
    if te.picking {
        col = col.push(
            container(mini_month(Mini {
                month: te.picker_month,
                selected: te.due,
                today: app.today,
                week_numbers: app.settings.week_numbers,
                first_day: app.settings.first_day,
                marks: None,
                nav: Some((Message::TaskEd(TaskMsg::PickerNav(-1)), Message::TaskEd(TaskMsg::PickerNav(1)))),
                title_msg: None,
                on_pick: Box::new(|d| Message::TaskEd(TaskMsg::Due(Some(d)))),
            }))
            .padding(10)
            .style(|t: &Theme| container::Style {
                background: Some(style::divider(t).into()),
                border: iced::border::rounded(10),
                ..Default::default()
            }),
        );
    }
    col = col.push(field_row(
        tr("List"),
        pick_list(app.task_list_choices(), te.list.clone(), |c| Message::TaskEd(TaskMsg::List(c))).width(Fill),
    ));
    col = col.push(
        text_editor(&te.notes)
            .placeholder(tr("Notes"))
            .on_action(|a| Message::TaskEd(TaskMsg::Notes(a)))
            .height(110)
            .padding(8),
    );
    col = col.push(
        row![
            button(text(tr("Delete")).size(14)).on_press(Message::TaskDelete).style(button::danger),
            horizontal_space(),
            button(text(tr("Cancel")).size(14)).on_press(Message::CloseModal).style(button::secondary),
            button(text(tr("Save")).size(14)).on_press(Message::TaskSave).style(button::primary).padding([6, 22]),
        ]
        .spacing(8),
    );
    card(col, 520.0)
}

fn cal_form<'a>(app: &'a App, f: &'a CalForm) -> Element<'a, Message> {
    let acct = app.accounts.iter().find(|a| a.id == f.account_id);
    let title = if f.cal_id.is_some() { tr("Edit calendar") } else { tr("New calendar") };
    let mut col = column![
        text(title).size(20),
        muted_text(acct.map(|a| format!("{} · {}", a.provider, a.name)).unwrap_or_default(), 13),
        text_input(tr("Calendar name"), &f.name)
            .on_input(Message::CalFormName)
            .on_submit(Message::CalFormSave)
            .padding(8),
    ]
    .spacing(12);
    if f.busy {
        col = col.push(text(tr("Working…")).size(14));
    }
    if !f.error.is_empty() {
        col = col.push(text(f.error.clone()).size(14).style(|t: &Theme| text::Style { color: Some(t.palette().danger) }));
    }
    let mut actions = Row::new().spacing(8).align_y(Alignment::Center);
    if f.cal_id.is_some() {
        let label = if f.confirm_delete { "Delete for good — all its events too" } else { tr("Delete calendar") };
        let mut b = button(text(label).size(14)).style(button::danger);
        if !f.busy {
            b = b.on_press(Message::CalFormDelete);
        }
        actions = actions.push(b);
    }
    let mut save = button(text(tr("Save")).size(14)).style(button::primary).padding([6, 20]);
    if !f.busy {
        save = save.on_press(Message::CalFormSave);
    }
    actions = actions
        .push(horizontal_space())
        .push(button(text(tr("Cancel")).size(14)).on_press(Message::CloseModal).style(button::secondary))
        .push(save);
    col = col.push(actions);
    card(col, 480.0)
}

// ---------------------------------------------------------------- details

pub fn describe_rrule(rule: &str) -> String {
    let mut freq = "";
    let mut interval = 1u32;
    let mut byday = vec![];
    let mut end = String::new();
    for part in rule.trim_start_matches("RRULE:").split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k {
            "FREQ" => freq = v,
            "INTERVAL" => interval = v.parse().unwrap_or(1),
            "BYDAY" => {
                byday = v
                    .split(',')
                    .map(|d| {
                        let code = &d[d.len().saturating_sub(2)..];
                        let prefix = &d[..d.len().saturating_sub(2)];
                        let name = match code {
                            "MO" => "Mon",
                            "TU" => "Tue",
                            "WE" => "Wed",
                            "TH" => "Thu",
                            "FR" => "Fri",
                            "SA" => "Sat",
                            _ => "Sun",
                        };
                        match prefix {
                            "" => name.to_string(),
                            "1" | "+1" => format!("first {name}"),
                            "2" => format!("second {name}"),
                            "3" => format!("third {name}"),
                            "4" => format!("fourth {name}"),
                            "-1" => format!("last {name}"),
                            p => format!("{p} {name}"),
                        }
                    })
                    .collect()
            }
            "COUNT" => end = format!(", {v} times"),
            "UNTIL" => {
                if let Ok(d) = chrono::NaiveDate::parse_from_str(&v[..8.min(v.len())], "%Y%m%d") {
                    end = format!(", until {}", d.lformat("%b %-d, %Y"));
                }
            }
            _ => {}
        }
    }
    let unit = match freq {
        "DAILY" => "day",
        "WEEKLY" => "week",
        "MONTHLY" => "month",
        "YEARLY" => "year",
        _ => return format!("Repeats ({rule})"),
    };
    let mut s = if interval == 1 {
        format!("Every {unit}")
    } else {
        format!("Every {interval} {unit}s")
    };
    if !byday.is_empty() {
        if byday.join(",") == "Mon,Tue,Wed,Thu,Fri" {
            s = if interval == 1 { "Every weekday".into() } else { format!("{s} on weekdays") };
        } else {
            s.push_str(&format!(" on {}", byday.join(", ")));
        }
    }
    s + &end
}

fn info_row<'a>(name: &'a str, value: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![muted_text(name, 13).width(90), value.into()].spacing(10).into()
}

fn details<'a>(app: &'a App, d: &'a Details) -> Element<'a, Message> {
    let o = &d.occ;
    let Some(ev) = app.events.iter().find(|e| e.id == o.event_id) else {
        return card(
            column![text("This event no longer exists.").size(16), button(tr("Close")).on_press(Message::CloseModal)].spacing(12),
            420.0,
        );
    };
    let cal = app.cal_map.get(&ev.calendar_id);
    let acct = app.account_of_calendar(ev.calendar_id);
    let read_only = cal.map(|c| c.read_only).unwrap_or(true);

    let mut col = Column::new().spacing(12);
    col = col.push(
        row![
            container(Space::new(6, 46)).style(style::color_box(o.color)),
            column![
                text(o.title.clone()).size(22),
                muted_text(app.occ_when(o), 14),
            ]
            .spacing(4)
        ]
        .spacing(14)
        .align_y(Alignment::Center),
    );
    col = col.push(horizontal_rule(1));
    let master_rule = if !ev.rrule.is_empty() {
        Some(ev.rrule.clone())
    } else if ev.recurrence_id.is_some() {
        app.events
            .iter()
            .find(|e| e.uid == ev.uid && e.calendar_id == ev.calendar_id && e.recurrence_id.is_none())
            .map(|m| m.rrule.clone())
            .filter(|r| !r.is_empty())
    } else {
        None
    };
    if let Some(r) = master_rule {
        col = col.push(info_row(tr("Repeats"), text(describe_rrule(&r)).size(14)));
    } else if !ev.series_id.is_empty() {
        col = col.push(info_row(tr("Repeats"), text("Part of a repeating series").size(14)));
    }
    if let Some(link) = ev.join_link() {
        let host = link.split('/').nth(2).unwrap_or("video call").to_string();
        col = col.push(info_row(
            tr("Video call"),
            row![
                button(text(tr("Join")).size(14)).on_press(Message::OpenUrl(link.clone())).style(button::primary).padding([4, 16]),
                muted_text(host, 12),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ));
    }
    if !ev.location.is_empty() {
        let q: String = url::form_urlencoded::byte_serialize(ev.location.as_bytes()).collect();
        let is_link = ev.location.starts_with("http");
        let target = if is_link {
            ev.location.clone()
        } else {
            format!("https://www.openstreetmap.org/search?query={q}")
        };
        col = col.push(info_row(
            tr("Where"),
            button(text(ev.location.clone()).size(14))
                .on_press(Message::OpenUrl(target))
                .style(button::text)
                .padding(0),
        ));
    }
    if let Some(c) = cal {
        let acct_name = acct
            .map(|a| if a.kind == AccountKind::Local { String::new() } else { format!("  ·  {}", a.name) })
            .unwrap_or_default();
        col = col.push(info_row(
            tr("Calendar"),
            row![
                container(Space::new(10, 10)).style(style::color_box(c.color)),
                text(format!("{}{}", c.name, acct_name)).size(14)
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ));
    }
    if !ev.reminders.is_empty() {
        let s = ev.reminders.iter().map(|m| Reminder(*m).to_string()).collect::<Vec<_>>().join(", ");
        col = col.push(info_row(tr("Reminder"), text(s).size(14)));
    }
    if !ev.organizer.is_empty() || !ev.attendees.is_empty() {
        let mut people = Column::new().spacing(3);
        if !ev.organizer.is_empty() {
            people = people.push(text(format!("{}  (organizer)", ev.organizer)).size(14));
        }
        for a in ev.attendees.iter().filter(|a| !a.email.eq_ignore_ascii_case(&ev.organizer)) {
            let who = if a.name.is_empty() { a.email.clone() } else { format!("{} <{}>", a.name, a.email) };
            people = people.push(
                row![text(who).size(14), muted_text(a.status.label(), 12)]
                    .spacing(8)
                    .align_y(Alignment::Center),
            );
        }
        col = col.push(info_row(tr("Guests"), people));
    }
    if !ev.description.is_empty() {
        col = col.push(info_row(
            tr("Notes"),
            scrollable(text(ev.description.clone()).size(14)).height(Length::Shrink).width(Fill),
        ));
    }
    if let Some(my) = ev.my_status {
        let b = |label: &'a str, st: PartStat| {
            let mut btn = button(text(label).size(14)).padding([5, 14]).style(if my == st {
                button::primary
            } else {
                button::secondary
            });
            if !d.busy {
                btn = btn.on_press(Message::Rsvp(st));
            }
            btn
        };
        col = col.push(info_row(
            tr("Going?"),
            row![
                b(tr("Yes"), PartStat::Accepted),
                b(tr("Maybe"), PartStat::Tentative),
                b(tr("No"), PartStat::Declined)
            ]
            .spacing(8),
        ));
    }

    col = col.push(horizontal_rule(1));
    match d.pending {
        Some(p) => {
            let verb = if p == Pending::Edit { tr("Edit") } else { tr("Delete") };
            let recurring = o.recurring;
            let mut r = Row::new().spacing(8).align_y(Alignment::Center);
            if recurring {
                r = r
                    .push(text(format!("{verb} a repeating event:")).size(14))
                    .push(horizontal_space())
                    .push(button(text(tr("Only this one")).size(14)).on_press(Message::ScopeChosen(Scope::One)).style(
                        if p == Pending::Delete { button::danger } else { button::primary },
                    ))
                    .push(button(text(tr("All events in the series")).size(14)).on_press(Message::ScopeChosen(Scope::All)).style(
                        if p == Pending::Delete { button::danger } else { button::primary },
                    ));
            } else {
                r = r
                    .push(text(tr("Delete this event?")).size(14))
                    .push(horizontal_space())
                    .push(button(text(tr("Delete")).size(14)).on_press(Message::ScopeChosen(Scope::All)).style(button::danger));
            }
            r = r.push(button(text(tr("Cancel")).size(14)).on_press(Message::CancelPending).style(button::secondary));
            col = col.push(r);
        }
        None => {
            let mut actions = Row::new().spacing(8).align_y(Alignment::Center);
            if !read_only {
                actions = actions
                    .push(button(text(tr("Edit")).size(14)).on_press(Message::DetailsAction(Pending::Edit)).style(button::primary))
                    .push(button(text(tr("Delete")).size(14)).on_press(Message::DetailsAction(Pending::Delete)).style(button::secondary));
            }
            actions = actions
                .push(button(text(tr("Duplicate")).size(14)).on_press(Message::Duplicate).style(button::secondary))
                .push(button(style::sym_text(tr("Share ▾")).size(14)).on_press(Message::ToggleShare).style(button::secondary))
                .push(horizontal_space())
                .push(button(text(tr("Close")).size(14)).on_press(Message::CloseModal).style(button::text));
            col = col.push(actions);
            if d.share_open {
                col = col.push(
                    row![
                        muted_text(tr("Share via"), 13),
                        button(text(tr("Copy text")).size(13)).on_press(Message::Share(ShareKind::Copy)).style(button::secondary),
                        button(text("WhatsApp").size(13)).on_press(Message::Share(ShareKind::WhatsApp)).style(button::secondary),
                        button(text(tr("E-mail")).size(13)).on_press(Message::Share(ShareKind::Email)).style(button::secondary),
                        button(text(tr("Save .ics file")).size(13)).on_press(Message::Share(ShareKind::Ics)).style(button::secondary),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
        }
    }
    card(col, 560.0)
}

// ---------------------------------------------------------------- editor

fn date_button<'a>(ed: &'a Editor, f: DateField, d: chrono::NaiveDate) -> Element<'a, Message> {
    let active = ed.picking == Some(f);
    button(text(d.lformat("%a, %b %-d, %Y").to_string()).size(14))
        .on_press(Message::Ed(EdMsg::PickDate(f)))
        .padding([6, 12])
        .style(if active { button::primary } else { button::secondary })
        .into()
}

fn palette_grid<'a>(selected: Option<u32>, on_pick: impl Fn(Option<u32>) -> Message + 'a, size: f32) -> Element<'a, Message> {
    palette_grid_of(style::palette_170(), selected, on_pick, size)
}

fn palette_grid_of<'a>(colors: Vec<u32>, selected: Option<u32>, on_pick: impl Fn(Option<u32>) -> Message + 'a, size: f32) -> Element<'a, Message> {
    let mut grid = Column::new().spacing(3);
    for chunk in colors.chunks(17) {
        let mut r = Row::new().spacing(3);
        for c in chunk {
            r = r.push(
                button(Space::new(size, size))
                    .on_press(on_pick(Some(*c)))
                    .padding(0)
                    .style(style::swatch(*c, selected == Some(*c))),
            );
        }
        grid = grid.push(r);
    }
    grid.into()
}

fn editor<'a>(app: &'a App, ed: &'a Editor) -> Element<'a, Message> {
    let title = if ed.is_new {
        tr("New event")
    } else if ed.only_occurrence.is_some() {
        tr("Edit this occurrence")
    } else if !ed.base.push_target.is_empty() {
        tr("Edit all events in the series")
    } else {
        tr("Edit event")
    };
    let mut col = Column::new().spacing(12);
    col = col.push(text(title).size(20));
    if ed.is_new {
        col = col.push(
            text_input("Quick add: type “Lunch with Sam Friday 1pm at Blue Door” and press Enter", &ed.quick)
                .id(app.title_id.clone())
                .on_input(|s| Message::Ed(EdMsg::Quick(s)))
                .on_submit(Message::Ed(EdMsg::QuickApply))
                .padding(10)
                .size(15),
        );
    }
    let title_input = text_input(tr("Title"), &ed.title);
    let title_input = if ed.is_new { title_input } else { title_input.id(app.title_id.clone()) };
    col = col.push(
        title_input
            .on_input(|s| Message::Ed(EdMsg::Title(s)))
            .on_submit(Message::EditorSave)
            .size(18)
            .padding(10),
    );
    col = col.push(
        text_input(tr("Location or meeting link"), &ed.location)
            .on_input(|s| Message::Ed(EdMsg::Location(s)))
            .padding(8),
    );
    let series_edit_ms = !ed.base.push_target.is_empty();
    if series_edit_ms {
        col = col.push(muted_text("Outlook series: the new time applies to every occurrence (dates stay as they are).", 13));
    }
    {
        col = col.push(field_row(
            tr("All day"),
            toggler(ed.all_day).on_toggle(|b| Message::Ed(EdMsg::AllDay(b))),
        ));
        let times = &app.time_options[..];
        let mut start = row![date_button(ed, DateField::Start, ed.start_date)].spacing(8).align_y(Alignment::Center);
        let mut end = row![date_button(ed, DateField::End, ed.end_date)].spacing(8).align_y(Alignment::Center);
        if !ed.all_day {
            let st = super::editor::TimeOpt { h24: app.settings.time_24h, ..ed.start_time };
            let et = super::editor::TimeOpt { h24: app.settings.time_24h, ..ed.end_time };
            start = start.push(pick_list(times, Some(st), |t| Message::Ed(EdMsg::StartTime(t))).width(120));
            end = end.push(pick_list(times, Some(et), |t| Message::Ed(EdMsg::EndTime(t))).width(120));
        }
        col = col.push(field_row(tr("Starts"), start));
        col = col.push(field_row(tr("Ends"), end));
        if !ed.all_day {
            let tzrow: Element<Message> = if ed.tz_open {
                iced::widget::combo_box(&app.tz_state, "Type a city or zone, e.g. Chicago", Some(&ed.tz), |t| {
                    Message::Ed(EdMsg::Tz(t))
                })
                .width(320)
                .into()
            } else {
                button(text(ed.tz.replace('_', " ")).size(13))
                    .on_press(Message::Ed(EdMsg::ToggleTz))
                    .style(button::text)
                    .padding(0)
                    .into()
            };
            col = col.push(field_row(tr("Time zone"), tzrow));
        }
    }
    if ed.picking.is_some() && ed.picking != Some(DateField::Until) {
        col = col.push(picker(app, ed));
    }
    let ms_existing = !ed.is_new && (!ed.base.series_id.is_empty() || series_edit_ms);
    if ed.only_occurrence.is_none() && !ms_existing {
        col = col.push(field_row(
            tr("Repeat"),
            pick_list(&Repeat::ALL[..], Some(ed.repeat), |r| Message::Ed(EdMsg::Repeat(r))).width(260),
        ));
        if ed.repeat == Repeat::Custom {
            col = col.push(field_row(
                tr("Rule"),
                text_input("FREQ=WEEKLY;BYDAY=MO,WE", &ed.custom)
                    .on_input(|s| Message::Ed(EdMsg::Custom(s)))
                    .padding(6),
            ));
        }
        if ed.repeat != Repeat::Never {
            let mut r = row![pick_list(&RepeatEnd::ALL[..], Some(ed.repeat_end), |r| Message::Ed(EdMsg::RepeatEnd(r))).width(200)]
                .spacing(8)
                .align_y(Alignment::Center);
            match ed.repeat_end {
                RepeatEnd::OnDate => r = r.push(date_button(ed, DateField::Until, ed.until)),
                RepeatEnd::After => {
                    r = r
                        .push(text_input("10", &ed.count).on_input(|s| Message::Ed(EdMsg::Count(s))).width(70).padding(6))
                        .push(muted_text(tr("times"), 13))
                }
                RepeatEnd::Never => {}
            }
            col = col.push(field_row(tr("Repeat for"), r));
            if ed.picking == Some(DateField::Until) {
                col = col.push(picker(app, ed));
            }
        }
    }
    let can_move = ed.only_occurrence.is_none() && !ms_existing;
    let choices = app.calendar_choices(true);
    let cal_pick = pick_list(choices, ed.calendar.clone(), |c| Message::Ed(EdMsg::Calendar(c))).width(Fill);
    if can_move || ed.is_new {
        col = col.push(field_row(tr("Calendar"), cal_pick));
    }
    let mut rems = Column::new().spacing(6);
    for (i, r) in ed.reminders.iter().enumerate() {
        rems = rems.push(
            row![
                pick_list(Reminder::options()[1..].to_vec(), Some(*r), move |r| Message::Ed(EdMsg::ReminderAt(i, r))).width(220),
                button(text("✕").size(13).font(style::SYMBOLS)).on_press(Message::Ed(EdMsg::RemoveReminder(i))).style(button::text).padding([2, 8]),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    if ed.reminders.len() < 5 {
        rems = rems.push(
            button(text(if ed.reminders.is_empty() { tr("+ Add a reminder") } else { tr("+ Add another") }).size(13))
                .on_press(Message::Ed(EdMsg::AddReminder))
                .style(button::text)
                .padding(0),
        );
    }
    col = col.push(row![label(tr("Reminders")), rems].spacing(10));
    let cal_color = ed
        .calendar
        .as_ref()
        .and_then(|c| app.cal_map.get(&c.id))
        .map(|c| c.color)
        .unwrap_or(app.settings.accent);
    let shown = ed.color.unwrap_or(cal_color);
    col = col.push(field_row(
        tr("Color"),
        row![
            button(Space::new(22, 22))
                .on_press(Message::Ed(EdMsg::ToggleColor))
                .padding(0)
                .style(style::swatch(shown, ed.color_open)),
            muted_text(if ed.color.is_some() { tr("Own color") } else { tr("Calendar color") }, 13),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ));
    if ed.color_open {
        col = col.push(column![
            if app.settings.event_colors.is_empty() {
                palette_grid(ed.color, |c| Message::Ed(EdMsg::Color(c)), 16.0)
            } else {
                palette_grid_of(app.settings.event_colors.clone(), ed.color, |c| Message::Ed(EdMsg::Color(c)), 22.0)
            },
            button(text(tr("Use the calendar's color")).size(13))
                .on_press(Message::Ed(EdMsg::Color(None)))
                .style(button::text)
                .padding([4, 0])
        ]);
    }
    let acct_kind = ed
        .calendar
        .as_ref()
        .and_then(|c| app.cal_map.get(&c.id))
        .and_then(|c| app.accounts.iter().find(|a| a.id == c.account_id))
        .map(|a| a.kind);
    if !ed.base.meeting_url.is_empty() {
        col = col.push(field_row(
            tr("Video call"),
            button(text(ed.base.meeting_url.clone()).size(13))
                .on_press(Message::OpenUrl(ed.base.meeting_url.clone()))
                .style(button::text)
                .padding(0),
        ));
    } else if matches!(acct_kind, Some(AccountKind::Google) | Some(AccountKind::Microsoft)) {
        let label = if acct_kind == Some(AccountKind::Google) { tr("Add a Google Meet link") } else { tr("Add a Microsoft Teams link") };
        col = col.push(field_row(
            tr("Video call"),
            iced::widget::checkbox(label, ed.add_meeting).on_toggle(|b| Message::Ed(EdMsg::AddMeeting(b))).text_size(14),
        ));
    }
    let mut invite = row![text_input(tr("E-mail addresses, separated by commas"), &ed.invitees)
        .on_input(|s| Message::Ed(EdMsg::Invitees(s)))
        .padding(6)]
    .spacing(8)
    .align_y(Alignment::Center);
    if !ed.invitee_list().is_empty() && matches!(acct_kind, Some(AccountKind::Google) | Some(AccountKind::Microsoft)) {
        let mut b = button(text(if ed.checking { tr("Checking…") } else { tr("Check availability") }).size(13)).style(button::secondary);
        if !ed.checking {
            b = b.on_press(Message::CheckAvailability);
        }
        invite = invite.push(b);
    }
    col = col.push(field_row(tr("Invite"), invite));
    if let Some(av) = &ed.availability {
        let mut list = Column::new().spacing(4);
        match av {
            Err(e) => list = list.push(muted_text(e.clone(), 13)),
            Ok(people) => {
                let tz = crate::ics::resolve_tz(&ed.tz).unwrap_or(chrono_tz::UTC);
                let mk = |d: chrono::NaiveDate, m: u32| {
                    use chrono::TimeZone;
                    tz.from_local_datetime(&d.and_hms_opt(m / 60, m % 60, 0).unwrap())
                        .earliest()
                        .map(|x| x.with_timezone(&chrono::Utc))
                };
                let (s0, e0) = (mk(ed.start_date, ed.start_time.minutes), mk(ed.end_date, ed.end_time.minutes));
                for (who, r) in people {
                    let line: Element<Message> = match r {
                        Err(e) => muted_text(format!("{who}: can't see their calendar ({e})"), 13).into(),
                        Ok(busy) => {
                            let clash = match (s0, e0) {
                                (Some(a), Some(b)) if !ed.all_day => busy.iter().any(|(bs, be)| *bs < b && *be > a),
                                _ => false,
                            };
                            let slots = busy
                                .iter()
                                .map(|(a, b)| format!("{}–{}", app.fmt_time(a.with_timezone(&Local)), app.fmt_time(b.with_timezone(&Local))))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let msg = if clash {
                                format!("✗ {who} is busy then. Busy: {slots}")
                            } else if busy.is_empty() {
                                format!("✓ {who} is free all day")
                            } else {
                                format!("✓ {who} is free then. Busy: {slots}")
                            };
                            style::sym_text(msg)
                                .size(13)
                                .style(move |t: &Theme| text::Style {
                                    color: Some(if clash { t.palette().danger } else { t.palette().success }),
                                })
                                .into()
                        }
                    };
                    list = list.push(line);
                }
            }
        }
        col = col.push(row![label(""), list].spacing(10));
    }
    col = col.push(
        text_editor(&ed.notes)
            .placeholder(tr("Notes"))
            .on_action(|a| Message::Ed(EdMsg::Notes(a)))
            .height(110)
            .padding(8),
    );
    if !ed.error.is_empty() {
        col = col.push(text(ed.error.clone()).size(14).style(|t: &Theme| text::Style {
            color: Some(t.palette().danger),
        }));
    }
    let mut actions = Row::new().spacing(8).align_y(Alignment::Center);
    let read_only = ed
        .calendar
        .as_ref()
        .and_then(|c| app.cal_map.get(&c.id))
        .map(|c| c.read_only)
        .unwrap_or(false);
    if !ed.is_new && !read_only {
        actions = actions.push(button(text(tr("Delete")).size(14)).on_press(Message::EditorDelete).style(button::danger));
    }
    actions = actions
        .push(horizontal_space())
        .push(button(text(tr("Cancel")).size(14)).on_press(Message::CloseModal).style(button::secondary))
        .push(button(text(tr("Save")).size(14)).on_press(Message::EditorSave).style(button::primary).padding([6, 22]));
    let body = container(scrollable(col.padding(iced::Padding { right: 14.0, ..Default::default() }))).max_height(640);
    card(column![body, actions].spacing(14), 600.0)
}

fn picker<'a>(app: &'a App, ed: &'a Editor) -> Element<'a, Message> {
    let sel = match ed.picking {
        Some(DateField::Start) => ed.start_date,
        Some(DateField::End) => ed.end_date,
        _ => ed.until,
    };
    container(mini_month(Mini {
        month: ed.picker_month,
        selected: Some(sel),
        today: app.today,
        week_numbers: app.settings.week_numbers,
        first_day: app.settings.first_day,
        marks: None,
        nav: Some((Message::Ed(EdMsg::PickerNav(-1)), Message::Ed(EdMsg::PickerNav(1)))),
        title_msg: None,
        on_pick: Box::new(|d| Message::Ed(EdMsg::Picked(d))),
    }))
    .padding(10)
    .width(Length::Shrink)
    .style(|t: &Theme| container::Style {
        background: Some(style::divider(t).into()),
        border: iced::border::rounded(10),
        ..Default::default()
    })
    .into()
}

// ---------------------------------------------------------------- color picker

fn color_picker<'a>(app: &'a App, t: ColorTarget) -> Element<'a, Message> {
    let (title, current, allow_none) = match t {
        ColorTarget::Calendar(id) => (
            format!("Color for “{}”", app.cal_map.get(&id).map(|c| c.name.as_str()).unwrap_or("calendar")),
            app.cal_map.get(&id).map(|c| c.color),
            false,
        ),
        ColorTarget::Accent => (tr("Accent color").to_string(), Some(app.settings.accent), false),
        ColorTarget::TextColor => (tr("Text color").to_string(), app.settings.text_color, true),
        ColorTarget::MenuColor => (tr("Menu color").to_string(), app.settings.menu_color, true),
        ColorTarget::WindowColor => (tr("Window color").to_string(), app.settings.window_color, true),
        ColorTarget::AddEventColor => (tr("Add an event color").to_string(), None, false),
        ColorTarget::Editor => (tr("Event color").to_string(), None, true),
    };
    let mut col = column![
        text(title).size(18),
        muted_text(tr("170 colors"), 12),
        if matches!(t, ColorTarget::Calendar(_)) && !app.settings.event_colors.is_empty() {
            palette_grid_of(app.settings.event_colors.clone(), current, Message::PickColor, 28.0)
        } else {
            palette_grid(current, Message::PickColor, 22.0)
        }
    ]
    .spacing(12);
    let mut actions = Row::new().spacing(8);
    if allow_none {
        actions = actions.push(button(text(tr("Default")).size(14)).on_press(Message::PickColor(None)).style(button::secondary));
    }
    actions = actions
        .push(horizontal_space())
        .push(button(text(tr("Close")).size(14)).on_press(Message::BackdropClicked).style(button::text));
    col = col.push(actions);
    card(col, 500.0)
}

// ---------------------------------------------------------------- settings

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LangChoice {
    pub code: &'static str,
    pub name: &'static str,
}

impl std::fmt::Display for LangChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.code.is_empty() {
            write!(f, "{} ({})", tr("Follow system"), self.name)
        } else {
            f.write_str(self.name)
        }
    }
}

fn lang_choices() -> Vec<LangChoice> {
    let sys = crate::i18n::system_language();
    let sys_name = crate::i18n::LANGS.iter().find(|(c, _)| *c == sys).map(|(_, n)| *n).unwrap_or("English");
    let mut v = vec![LangChoice { code: "", name: sys_name }];
    v.extend(crate::i18n::LANGS.iter().map(|(c, n)| LangChoice { code: c, name: n }));
    v
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Minutes(i64);
impl std::fmt::Display for Minutes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            m if m < 60 => write!(f, "{m} {}", tr("minutes")),
            60 => f.write_str(tr("1 hour")),
            m if m % 60 == 0 => write!(f, "{} {}", m / 60, tr("hours")),
            m => write!(f, "{} h {} min", m / 60, m % 60),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SyncEvery(u64);
impl std::fmt::Display for SyncEvery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str(tr("Only when I press sync")),
            1 => f.write_str(tr("Every minute")),
            60 => f.write_str(tr("Every hour")),
            m => write!(f, "{} {m} {}", tr("Every"), tr("minutes")),
        }
    }
}

fn settings<'a>(app: &'a App, tab: SettingsTab) -> Element<'a, Message> {
    let tabbtn = |label: &'a str, t: SettingsTab| {
        button(text(label).size(14))
            .on_press(Message::OpenSettings(t))
            .padding([6, 14])
            .style(style::segment(tab == t))
    };
    let tabs = row![
        tabbtn(tr("General"), SettingsTab::General),
        tabbtn(tr("Appearance"), SettingsTab::Appearance),
        tabbtn(tr("Accounts"), SettingsTab::Accounts),
    ]
    .spacing(4);
    let s = &app.settings;
    let mut col = Column::new().spacing(14);
    match tab {
        SettingsTab::General => {
            let langs = lang_choices();
            let cur = langs.iter().find(|l| l.code == s.language).copied();
            col = col
                .push(field_row(tr("Language"), pick_list(langs, cur, Message::SetLanguage).width(260)))
                .push(field_row(
                    tr("Week starts on"),
                    pick_list(&[FirstDay::Monday, FirstDay::Sunday, FirstDay::Saturday][..], Some(s.first_day), Message::SetFirstDay),
                ))
                .push(field_row(
                    tr("Week view shows"),
                    pick_list(
                        &[crate::settings::WeekSpan::Full, crate::settings::WeekSpan::Work, crate::settings::WeekSpan::Three][..],
                        Some(s.week_span),
                        Message::SetWeekSpan,
                    ),
                ))
                .push(field_row(tr("Week numbers"), toggler(s.week_numbers).on_toggle(Message::SetWeekNumbers)))
                .push(field_row(
                    tr("Working hours"),
                    row![
                        toggler(s.work_hours).on_toggle(Message::SetWorkHours).label(tr("Shade other hours and weekends")),
                        pick_list((0..24u32).collect::<Vec<_>>(), Some(s.work_start), Message::SetWorkStart).width(70),
                        text("–"),
                        pick_list((1..=24u32).collect::<Vec<_>>(), Some(s.work_end), Message::SetWorkEnd).width(70),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                ))
                .push(field_row(tr("24-hour clock"), toggler(s.time_24h).on_toggle(Message::Set24h)))
                .push(field_row(
                    tr("Event length"),
                    pick_list(
                        [15, 30, 45, 60, 90, 120].map(Minutes).to_vec(),
                        Some(Minutes(s.default_duration)),
                        |m| Message::SetDuration(m.0),
                    ),
                ))
                .push(field_row(
                    tr("Reminder"),
                    pick_list(Reminder::options(), Some(Reminder(s.default_reminder)), Message::SetDefaultReminder),
                ))
                .push(field_row(
                    tr("New events in"),
                    pick_list(
                        app.calendar_choices(true),
                        app.calendar_choices(true)
                            .into_iter()
                            .find(|c| Some(c.id) == s.default_calendar),
                        Message::SetDefaultCalendar,
                    )
                    .placeholder(tr("First calendar"))
                    .width(Fill),
                ))
                .push(field_row(
                    tr("Sync"),
                    pick_list([1, 2, 5, 15, 30, 60, 0].map(SyncEvery).to_vec(), Some(SyncEvery(s.sync_minutes)), |m| {
                        Message::SetSyncMinutes(m.0)
                    }),
                ))
                .push(field_row(tr("Reminders"), toggler(s.notifications).on_toggle(Message::SetNotifications)))
                .push(field_row(tr("New invitations"), toggler(s.notify_invites).on_toggle(Message::SetNotifyInvites).label(tr("Notify me when someone invites me"))))
                .push(field_row(
                    tr("Morning summary"),
                    row![
                        toggler(s.daily_summary).on_toggle(Message::SetDailySummary).label(tr("List today's events at")),
                        pick_list(summary_times(), Some(s.summary_time.clone()), Message::SetSummaryTime).width(100),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                ))
                .push(field_row(tr("Start at login"), toggler(s.autostart).on_toggle(Message::SetAutostart).label(tr("Open Calvista automatically, so new invitations are caught"))))
                .push(field_row(tr("Declined events"), toggler(s.show_declined).on_toggle(Message::SetShowDeclined)))
                .push(field_row(
                    tr("Import"),
                    row![
                        button(text(tr("Import an .ics file…")).size(14)).on_press(Message::ImportIcs).style(button::secondary),
                        button(text("Birthdays from contacts (.vcf)…").size(14)).on_press(Message::ImportBirthdays).style(button::secondary),
                    ]
                    .spacing(8),
                ))
                .push(muted_sym(
                    "Birthdays: export your contacts as a .vcf file (Google Contacts → Export → vCard, or from your phone). Google accounts also show Google's own Birthdays calendar when it's turned on in Google Calendar.",
                    12,
                ))
                .push(muted_sym(
                    tr("Shortcuts: ←/→ previous/next · T today · D W M Y L views · N new event · Ctrl+F search · Esc close"),
                    12,
                ));
        }
        SettingsTab::Appearance => {
            // Ready-made themes
            let mut grid = Row::new().spacing(10);
            for p in crate::themes::PRESETS {
                grid = grid.push(theme_tile(p, s.preset == p.name));
            }
            col = col
                .push(text(tr("Themes")).size(15))
                .push(grid.wrap())
                .push(muted_text(
                    if s.preset == "Custom" { tr("Your own theme. Pick a theme above to start over.") } else { tr("Pick a theme, then fine-tune it below.") },
                    12,
                ))
                .push(Space::with_height(6))
                .push(field_row(
                    tr("Light or dark"),
                    pick_list(&[ThemeMode::System, ThemeMode::Light, ThemeMode::Dark][..], Some(s.theme), Message::SetTheme),
                ))
                .push(field_row(
                    tr("Accent color"),
                    button(Space::new(28, 22))
                        .on_press(Message::OpenColorPicker(ColorTarget::Accent))
                        .padding(0)
                        .style(style::swatch(s.accent, false)),
                ))
                .push(field_row(tr("Menu color"), color_choice(s.menu_color, ColorTarget::MenuColor)))
                .push(field_row(tr("Window color"), color_choice(s.window_color, ColorTarget::WindowColor)))
                .push(field_row(tr("Text color"), color_choice(s.text_color, ColorTarget::TextColor)));

            // Event colors
            let mut chips = Row::new().spacing(8).align_y(Alignment::Center);
            if s.event_colors.is_empty() {
                chips = chips.push(text(tr("All colors")).size(14));
            }
            for c in &s.event_colors {
                let c = *c;
                chips = chips.push(
                    iced::widget::tooltip(
                        button(text("×").size(13).color(style::on_color(c)).align_x(Horizontal::Center))
                            .on_press(Message::RemoveEventColor(c))
                            .width(30)
                            .height(24)
                            .padding(0)
                            .style(style::swatch(c, false)),
                        text(tr("Remove this color")).size(12),
                        iced::widget::tooltip::Position::Bottom,
                    )
                    .padding(6)
                    .style(style::tooltip_style),
                );
            }
            chips = chips.push(
                button(text(tr("Add color…")).size(14)).on_press(Message::OpenColorPicker(ColorTarget::AddEventColor)).style(button::secondary),
            );
            if !s.event_colors.is_empty() {
                chips = chips.push(button(text(tr("Use all colors")).size(14)).on_press(Message::AllEventColors).style(button::text));
            } else {
                chips = chips.push(
                    button(text(tr("Light blue and purple")).size(14))
                        .on_press(Message::EventColorPreset(vec![0x4FC3F7, 0x9C27B0]))
                        .style(button::text),
                );
            }
            col = col
                .push(Space::with_height(6))
                .push(text(tr("Event colors")).size(15))
                .push(chips.wrap())
                .push(muted_text(
                    tr("Limit events to the colors you choose. Every event and calendar then shows in whichever chosen color is closest to its own, for example green becomes light blue."),
                    12,
                ));

            // Background pictures
            let mut pics = Row::new().spacing(8);
            for (id, label, _, _) in crate::themes::BACKGROUNDS {
                let selected = s.background == format!("builtin:{id}");
                let thumb = iced::widget::image(crate::themes::thumb(id).unwrap())
                    .content_fit(iced::ContentFit::Cover)
                    .width(88)
                    .height(55);
                pics = pics.push(
                    iced::widget::tooltip(
                        button(thumb).on_press(Message::SetBuiltinBackground(id)).padding(2).style(style::tile(selected)),
                        text(tr(label)).size(12),
                        iced::widget::tooltip::Position::Bottom,
                    )
                    .padding(6)
                    .style(style::tooltip_style),
                );
            }
            let current = if s.background.is_empty() { tr("None").to_string() } else { crate::themes::background_name(&s.background) };
            let mut own = row![
                text(current).size(14).width(Fill),
                button(text(tr("Your own picture…")).size(14)).on_press(Message::BrowseBackground).style(button::secondary)
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if !s.background.is_empty() {
                own = own.push(button(text(tr("Remove")).size(14)).on_press(Message::ClearBackground).style(button::text));
            }
            col = col
                .push(Space::with_height(6))
                .push(text(tr("Background picture")).size(15))
                .push(pics.wrap())
                .push(own);
            if !s.background.is_empty() {
                col = col.push(field_row(
                    tr("Picture strength"),
                    slider(0.35..=0.97, s.background_dim, Message::SetBgDim).step(0.01_f32).width(240),
                ));
                col = col.push(muted_text("Slide right for a calmer background, left to show more of the picture.", 12));
            }
        }
        SettingsTab::Accounts => {
            for a in &app.accounts {
                let status = match (&a.last_error, a.last_sync) {
                    (Some(e), _) => format!("Problem: {e}"),
                    (None, Some(t)) => format!("Synced {}", app.fmt_time(t.with_timezone(&Local))),
                    (None, None) if a.kind == AccountKind::Local => tr("Stored on this computer").to_string(),
                    _ => tr("Not synced yet").to_string(),
                };
                let mut head = row![
                    column![text(format!("{} — {}", a.provider, a.name)).size(15), muted_text(status, 12)].spacing(2).width(Fill),
                ]
                .spacing(8)
                .align_y(Alignment::Center);
                if a.kind != AccountKind::Local {
                    head = head.push(button(text(tr("Sync")).size(13)).on_press(Message::SyncAccount(a.id)).style(button::secondary));
                }
                if matches!(a.kind, AccountKind::Google | AccountKind::Microsoft) {
                    head = head.push(
                        iced::widget::tooltip(
                            button(text(tr("Sign in again")).size(13)).on_press(Message::Reauth(a.id)).style(button::text),
                            tr("Renews access, for example to turn on tasks for accounts added before version 1.2"),
                            iced::widget::tooltip::Position::Bottom,
                        )
                        .padding(6)
                        .style(style::tooltip_style),
                    );
                }
                if app.confirm_remove == Some(a.id) {
                    head = head
                        .push(button(text(tr("Remove for good")).size(13)).on_press(Message::ConfirmRemove(a.id)).style(button::danger))
                        .push(button(text(tr("Keep")).size(13)).on_press(Message::OpenSettings(SettingsTab::Accounts)).style(button::text));
                } else {
                    head = head.push(button(text(tr("Remove")).size(13)).on_press(Message::RemoveAccount(a.id)).style(button::text));
                }
                let mut cals = Column::new().spacing(4);
                for c in app.calendars.iter().filter(|c| c.account_id == a.id) {
                    cals = cals.push(
                        row![
                            container(Space::new(10, 10)).style(style::color_box(c.color)),
                            text(c.name.clone()).size(13).width(Fill),
                            muted_text(if c.read_only { tr("read-only") } else { "" }, 11),
                            button(text(tr("Export .ics")).size(12)).on_press(Message::ExportCalendar(c.id)).style(button::text).padding([0, 4]),
                            button(text(tr("Edit")).size(12)).on_press(Message::OpenCalForm(a.id, Some(c.id))).style(button::text).padding([0, 4]),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    );
                }
                if a.kind != AccountKind::Subscription {
                    cals = cals.push(
                        button(text(tr("+ New calendar")).size(12))
                            .on_press(Message::OpenCalForm(a.id, None))
                            .style(button::text)
                            .padding(0),
                    );
                }
                col = col.push(
                    container(column![head, cals].spacing(8))
                        .padding(12)
                        .width(Fill)
                        .style(|t: &Theme| container::Style {
                            border: iced::Border {
                                radius: 8.0.into(),
                                width: 1.0,
                                color: style::divider(t),
                            },
                            ..Default::default()
                        }),
                );
            }
            col = col.push(button(text(tr("+  Add an account")).size(14)).on_press(Message::OpenAddAccount).style(button::primary));
        }
    }
    let body = container(scrollable(col.padding(iced::Padding { right: 14.0, ..Default::default() }))).max_height(600);
    card(
        column![
            row![text(tr("Settings")).size(20), horizontal_space(), button(text(tr("Done")).size(14)).on_press(Message::CloseModal).style(button::primary)]
                .align_y(Alignment::Center),
            tabs,
            body
        ]
        .spacing(16),
        620.0,
    )
}

// ---------------------------------------------------------------- add account

fn add_account<'a>(a: &'a AddAccount) -> Element<'a, Message> {
    let Some(p) = a.provider else {
        let mut grid = Column::new().spacing(8);
        for pair in Provider::ALL.chunks(2) {
            let mut r = Row::new().spacing(8);
            for p in pair {
                r = r.push(
                    button(text(p.label()).size(14).align_x(Horizontal::Left))
                        .on_press(Message::AddProvider(Some(*p)))
                        .width(Fill)
                        .padding([12, 14])
                        .style(button::secondary),
                );
            }
            if pair.len() == 1 {
                r = r.push(Space::with_width(Fill));
            }
            grid = grid.push(r);
        }
        return card(
            column![
                row![text(tr("Add an account")).size(20), horizontal_space(), button(text(tr("Cancel")).size(14)).on_press(Message::CloseModal).style(button::text)]
                    .align_y(Alignment::Center),
                grid
            ]
            .spacing(16),
            580.0,
        );
    };
    let mut col = Column::new().spacing(12);
    col = col.push(
        row![
            button(style::sym_text(tr("‹ Back")).size(14)).on_press(Message::AddProvider(None)).style(button::text).padding(0),
            text(p.label()).size(20)
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    );
    let hide_help = matches!(p, Provider::Google | Provider::Microsoft) && !a.show_client;
    if !p.help().is_empty() && !hide_help {
        col = col.push(muted_sym(tr(p.help()), 13));
    }
    let input = |ph: &'a str, v: &'a str, f: Field| text_input(ph, v).on_input(move |s| Message::AddField(f, s)).padding(8);
    if p == Provider::Holidays {
        col = col.push(field_row(
            "Country",
            pick_list(HOLIDAY_REGIONS, a.holiday, Message::AddHoliday).placeholder("Choose…").width(Fill),
        ));
    }
    if p == Provider::Exchange {
        col = col
            .push(field_row(tr("Server"), input("mail.company.com", &a.url, Field::Url)))
            .push(field_row(tr("User name"), input("DOMAIN\\user or name@company.com", &a.user, Field::User)))
            .push(field_row(
                tr("Password"),
                input("Windows password", &a.pass, Field::Pass).secure(true).on_submit(Message::AddSubmit),
            ));
    }
    if p.is_caldav() {
        col = col
            .push(field_row(tr("Server"), input("https://…", &a.url, Field::Url)))
            .push(field_row(tr("User name"), input("E-mail address or user name", &a.user, Field::User)))
            .push(field_row(
                tr("Password"),
                input("Password or app password", &a.pass, Field::Pass).secure(true).on_submit(Message::AddSubmit),
            ));
    }
    match p {
        Provider::Google | Provider::Microsoft if !a.show_client => {
            col = col.push(
                row![
                    text(tr("Click Sign in, choose your account in the browser, and allow calendar access.")).size(14).width(Fill),
                    button(text(tr("Use a different client ID")).size(12))
                        .on_press(Message::AddShowClient)
                        .style(button::text)
                        .padding(0),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        Provider::Google => {
            col = col
                .push(field_row("Client ID", input("…apps.googleusercontent.com", &a.client_id, Field::ClientId)))
                .push(field_row("Client secret", input("GOCSPX-…", &a.client_secret, Field::ClientSecret).secure(true)));
        }
        Provider::Microsoft => {
            col = col.push(field_row(
                "Application ID",
                input("00000000-0000-0000-0000-000000000000", &a.client_id, Field::ClientId),
            ));
        }
        Provider::Subscription => {
            col = col
                .push(field_row(tr("Link"), input("https://… or webcal://…", &a.url, Field::Url)))
                .push(field_row(tr("Name"), input("Holidays, sports schedule…", &a.name, Field::Name)));
        }
        Provider::Local => {
            col = col.push(field_row(tr("Name"), input(tr("Calendar name"), &a.name, Field::Name).on_submit(Message::AddSubmit)));
        }
        _ => {}
    }
    if a.busy {
        let msg = if a.auth_url.is_empty() {
            tr("Connecting…")
        } else {
            tr("Waiting for you to finish signing in in your web browser…")
        };
        col = col.push(text(msg).size(14));
        if !a.auth_url.is_empty() {
            col = col.push(
                button(text(tr("Open the sign-in page again")).size(13))
                    .on_press(Message::OpenUrl(a.auth_url.clone()))
                    .style(button::text)
                    .padding(0),
            );
        }
    }
    if !a.error.is_empty() {
        col = col.push(text(a.error.clone()).size(14).style(|t: &Theme| text::Style {
            color: Some(t.palette().danger),
        }));
    }
    let action = match p {
        Provider::Google | Provider::Microsoft => tr("Sign in"),
        Provider::Local => tr("Create"),
        Provider::Holidays => tr("Subscribe"),
        Provider::Subscription => tr("Subscribe"),
        _ => tr("Connect"),
    };
    let mut go = button(text(action).size(14)).style(button::primary).padding([6, 20]);
    if !a.busy {
        go = go.on_press(Message::AddSubmit);
    }
    col = col.push(
        row![horizontal_space(), button(text(tr("Cancel")).size(14)).on_press(Message::CloseModal).style(button::secondary), go]
            .spacing(8),
    );
    let _ = iso_week;
    card(col, 560.0)
}


/// A swatch button for an optional color, or "Default" when unset.
fn color_choice<'a>(c: Option<u32>, target: ColorTarget) -> Element<'a, Message> {
    match c {
        Some(c) => button(Space::new(28, 22)).on_press(Message::OpenColorPicker(target)).padding(0).style(style::swatch(c, false)).into(),
        None => button(text(tr("Default — change…")).size(14)).on_press(Message::OpenColorPicker(target)).style(button::secondary).into(),
    }
}

/// A small preview of a ready-made theme: menu bar, window, accent and picture.
fn theme_tile<'a>(p: &'static crate::themes::Preset, selected: bool) -> Element<'a, Message> {
    let dark = matches!(p.mode, ThemeMode::Dark);
    let window = p.window.unwrap_or(if dark { 0x1E1F24 } else { 0xFBFBFD });
    let menu = p.menu.unwrap_or(window);
    let line = if style::luminance(window) < 0.22 { 0x5A5E66 } else { 0xD5D7DC };
    let bar = container(Space::new(Fill, 12)).style(move |_: &Theme| container::Style {
        background: Some(style::rgb(menu).into()),
        ..Default::default()
    });
    let body = container(
        column![
            row![
                container(Space::new(22, 7)).style(move |_: &Theme| container::Style {
                    background: Some(style::rgb(p.accent).into()),
                    border: iced::border::rounded(3),
                    ..Default::default()
                }),
                container(Space::new(30, 7)).style(move |_: &Theme| container::Style {
                    background: Some(style::rgba(line, 0.9).into()),
                    border: iced::border::rounded(3),
                    ..Default::default()
                }),
            ]
            .spacing(4),
            container(Space::new(40, 7)).style(move |_: &Theme| container::Style {
                background: Some(style::rgba(line, 0.9).into()),
                border: iced::border::rounded(3),
                ..Default::default()
            }),
        ]
        .spacing(5)
        .padding([7, 8]),
    )
    .width(Fill)
    .height(Fill)
    .style(move |_: &Theme| container::Style {
        background: Some(style::rgba(window, if p.background.is_empty() { 1.0 } else { 0.72 }).into()),
        ..Default::default()
    });
    let mut layers = iced::widget::Stack::new().width(104).height(62);
    if let Some(h) = p.background.strip_prefix("builtin:").and_then(crate::themes::thumb) {
        layers = layers.push(iced::widget::image(h).content_fit(iced::ContentFit::Cover).width(Fill).height(Fill));
    }
    layers = layers.push(column![bar, body]);
    button(column![layers, text(tr(p.name)).size(12)].spacing(4).align_x(Alignment::Center))
        .on_press(Message::ApplyPreset(p.name))
        .padding(4)
        .style(style::tile(selected))
        .into()
}


/// Choices for the morning summary: every half hour from 5:00 to 11:00.
fn summary_times() -> Vec<String> {
    (10..=22).map(|h| format!("{:02}:{:02}", h / 2, (h % 2) * 30)).collect()
}
