use super::style;
#[allow(unused_imports)]
use crate::i18n::{t as tr, LFormat};
use super::timegrid::{layout_blocks, TimeGrid};
use crate::app::{weekday_offset, App, ColorTarget, Message, SettingsTab, ViewMode};
use crate::model::{AccountKind, Occurrence};
use crate::settings::FirstDay;
use chrono::{Datelike, Duration, Local, NaiveDate, Timelike};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::Wrapping;
use iced::widget::{
    button, canvas, checkbox, column, container, horizontal_space, mouse_area, responsive, row, scrollable, text,
    text_input, tooltip, Column, Row, Space,
};
use iced::{Alignment, Element, Fill, Length, Theme};
use std::collections::{BTreeSet, HashSet};

pub const HOUR_H: f32 = 48.0;
pub const GUTTER: f32 = 58.0;

/// Muted text that may contain symbols (arrows, ✓ …); see `style::sym_text`.
pub fn muted_sym<'a>(s: impl Into<String>, size: u16) -> iced::widget::text::Rich<'a, Message, Theme, iced::Renderer> {
    style::sym_text(s).size(size).style(|t: &Theme| text::Style { color: Some(style::muted(t)) })
}

pub fn muted_text<'a>(s: impl text::IntoFragment<'a>, size: u16) -> text::Text<'a> {
    text(s).size(size).style(|t: &Theme| text::Style {
        color: Some(style::muted(t)),
    })
}

/// A built-in icon that follows the theme's text color (no font needed).
fn svg_btn<'a>(data: &'static [u8], msg: Message) -> button::Button<'a, Message> {
    let icon = iced::widget::svg(iced::widget::svg::Handle::from_memory(data))
        .width(18)
        .height(18)
        .style(|t: &Theme, _| iced::widget::svg::Style { color: Some(t.palette().text) });
    button(icon).on_press(msg).padding([7, 10]).style(style::flat)
}

fn icon_btn<'a>(label: &'a str, msg: Message) -> button::Button<'a, Message> {
    button(text(label).size(18).align_x(Horizontal::Center))
        .on_press(msg)
        .padding([4, 10])
        .style(style::flat)
}

pub fn iso_week(d: NaiveDate) -> u32 {
    d.iso_week().week()
}

/// Week number for a row that starts on `row_start`.
pub fn row_week(row_start: NaiveDate, fd: FirstDay) -> u32 {
    let thursday_like = match fd {
        FirstDay::Monday => row_start + Duration::days(3),
        FirstDay::Sunday => row_start + Duration::days(4),
        FirstDay::Saturday => row_start + Duration::days(5),
    };
    iso_week(thursday_like)
}

pub fn weekday_names(fd: FirstDay, long: bool) -> Vec<String> {
    let base = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(); // a Monday
    let off = fd.weekday().num_days_from_monday() as i64;
    (0..7)
        .map(|i| {
            let d = base + Duration::days(off + i);
            if long {
                d.lformat("%A").to_string()
            } else {
                d.lformat("%a").to_string()
            }
        })
        .collect()
}

// ---------------------------------------------------------------- header

pub fn header(app: &App) -> Element<'_, Message> {
    let wk = |d: NaiveDate| {
        if app.settings.week_numbers {
            format!("  ·  {} {}", tr("Week"), iso_week(d))
        } else {
            String::new()
        }
    };
    let title = match app.view {
        ViewMode::Month => app.cursor.lformat("%B %Y").to_string(),
        ViewMode::Week => {
            let (a, b) = app.range();
            let span = if a.month() == b.month() {
                format!("{} – {}", a.lformat("%B %-d"), b.format("%-d, %Y"))
            } else if a.year() == b.year() {
                format!("{} – {}", a.lformat("%b %-d"), b.lformat("%b %-d, %Y"))
            } else {
                format!("{} – {}", a.lformat("%b %-d, %Y"), b.lformat("%b %-d, %Y"))
            };
            format!("{span}{}", wk(a + Duration::days((b - a).num_days() / 2)))
        }
        ViewMode::Day => format!("{}{}", app.cursor.lformat("%A, %B %-d, %Y"), wk(app.cursor)),
        ViewMode::Year => app.cursor.format("%Y").to_string(),
        ViewMode::List => format!("{} {}", tr("Agenda from"), app.cursor.lformat("%B %-d, %Y")),
        ViewMode::Tasks => tr("Tasks").to_string(),
        ViewMode::Notes => tr("Sticky notes").to_string(),
    };

    let seg = |label: &'static str, v: ViewMode| {
        button(text(label).size(14).wrapping(Wrapping::None))
            .on_press(Message::SetView(v))
            .padding([5, 12])
            .style(style::segment(app.view == v && app.search.is_empty()))
    };
    let left = row![
        tooltip(svg_btn(include_bytes!("../../assets/menu.svg"), Message::ToggleSidebar), tr("Show or hide the side panel"), tooltip::Position::Bottom).padding(6).style(style::tooltip_style),
        svg_btn(include_bytes!("../../assets/left.svg"), Message::Prev),
        svg_btn(include_bytes!("../../assets/right.svg"), Message::Next),
        button(text(tr("Today")).size(14))
            .on_press(Message::Today)
            .padding([5, 12])
            .style(button::secondary),
        container(text(title).size(21).wrapping(Wrapping::None)).width(Fill).clip(true),
    ]
    .spacing(6)
    .width(Fill)
    .align_y(Alignment::Center);

    let views = container(
        row![
            seg(tr("Day"), ViewMode::Day),
            seg(
                match app.settings.week_span {
                    crate::settings::WeekSpan::Full => tr("Week"),
                    crate::settings::WeekSpan::Work => tr("Work week"),
                    crate::settings::WeekSpan::Three => tr("3 days"),
                },
                ViewMode::Week,
            ),
            seg(tr("Month"), ViewMode::Month),
            seg(tr("Year"), ViewMode::Year),
            seg(tr("List"), ViewMode::List),
            seg(tr("Tasks"), ViewMode::Tasks),
            seg(tr("Notes"), ViewMode::Notes),
        ]
        .spacing(2),
    )
    .padding(2)
    .style(|t: &Theme| container::Style {
        background: Some(style::divider(t).into()),
        border: iced::border::rounded(8),
        ..Default::default()
    });

    let search = text_input(tr("Search events"), &app.search)
        .id(app.search_id.clone())
        .on_input(Message::Search)
        .padding([6, 10])
        .size(14)
        .width(180);

    let sync_label = if app.syncing { tr("Syncing…") } else { tr("Sync") };
    let right = row![
        views,
        search,
        tooltip(
            button(text(tr("Print")).size(14)).on_press(Message::Print).padding([5, 10]).style(style::flat),
            tr("Print this view (Ctrl+P)"),
            tooltip::Position::Bottom
        )
        .padding(6)
        .style(style::tooltip_style),
        tooltip(
            button(text(sync_label).size(14)).on_press(Message::SyncNow).padding([5, 10]).style(style::flat),
            tr("Sync all accounts now"),
            tooltip::Position::Bottom
        ).padding(6).style(style::tooltip_style),
        tooltip(
            svg_btn(include_bytes!("../../assets/gear.svg"), Message::OpenSettings(SettingsTab::General)),
            tr("Settings"),
            tooltip::Position::Bottom
        ).padding(6).style(style::tooltip_style),
        button(text(tr("+  New event")).size(14).wrapping(Wrapping::None))
            .on_press(Message::NewEvent(None))
            .padding([6, 14])
            .style(button::primary),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    // A menu color of its own replaces the usual light tint.
    let tint = app.settings.menu_color.is_none();
    container(row![left, right].spacing(10).align_y(Alignment::Center))
        .padding([8, 12])
        .width(Fill)
        .style(move |t: &Theme| container::Style {
            border: iced::Border {
                width: 0.0,
                ..Default::default()
            },
            background: tint.then(|| style::divider(t).scale_alpha(0.5).into()),
            ..Default::default()
        })
        .into()
}

// ---------------------------------------------------------------- mini month

pub struct Mini<'a> {
    pub month: NaiveDate,
    pub selected: Option<NaiveDate>,
    pub today: NaiveDate,
    pub week_numbers: bool,
    pub first_day: FirstDay,
    pub marks: Option<std::rc::Rc<HashSet<NaiveDate>>>,
    pub nav: Option<(Message, Message)>,
    pub title_msg: Option<Message>,
    pub on_pick: Box<dyn Fn(NaiveDate) -> Message + 'a>,
}

pub fn mini_month<'a>(m: Mini<'a>) -> Element<'a, Message> {
    let first = m.month.with_day(1).unwrap();
    let start = first - Duration::days(weekday_offset(first, m.first_day));
    let cw = 28.0;
    let title_txt = text(first.lformat("%B %Y").to_string()).size(14);
    let title: Element<Message> = match m.title_msg {
        Some(msg) => button(title_txt).on_press(msg).style(style::flat).padding([2, 6]).into(),
        None => container(title_txt).padding([2, 6]).into(),
    };
    let mut head = row![title, horizontal_space()].align_y(Alignment::Center);
    if let Some((p, n)) = m.nav {
        head = head
            .push(svg_btn(include_bytes!("../../assets/left.svg"), p).padding([2, 4]))
            .push(svg_btn(include_bytes!("../../assets/right.svg"), n).padding([2, 4]));
    }
    let mut names = Row::new();
    if m.week_numbers {
        names = names.push(Space::with_width(26));
    }
    for n in weekday_names(m.first_day, false) {
        names = names.push(
            muted_text(n.chars().take(2).collect::<String>(), 11)
                .width(cw)
                .align_x(Horizontal::Center),
        );
    }
    let mut grid = Column::new().push(names).spacing(1);
    for w in 0..6 {
        let rs = start + Duration::days(w * 7);
        if w == 5 && rs.month() != first.month() {
            break;
        }
        let mut r = Row::new().align_y(Alignment::Center);
        if m.week_numbers {
            r = r.push(
                muted_text(row_week(rs, m.first_day).to_string(), 10)
                    .width(26)
                    .align_x(Horizontal::Center),
            );
        }
        for i in 0..7 {
            let d = rs + Duration::days(i);
            let other = d.month() != first.month();
            let marked = m.marks.as_ref().map(|s| s.contains(&d)).unwrap_or(false);
            let is_today = d == m.today;
            let label = text(d.day().to_string())
                .size(12)
                .width(Fill)
                .align_x(Horizontal::Center)
                .style(move |t: &Theme| text::Style {
                    color: if is_today {
                        None
                    } else if marked {
                        Some(t.palette().primary)
                    } else if other {
                        Some(style::muted(t).scale_alpha(0.7))
                    } else {
                        None
                    },
                });
            let label = if marked && !is_today { label.font(iced::Font { weight: iced::font::Weight::Bold, ..Default::default() }) } else { label };
            r = r.push(
                button(label)
                    .on_press((m.on_pick)(d))
                    .width(cw)
                    .height(cw)
                    .padding(iced::Padding { top: 6.0, ..Default::default() })
                    .style(style::day_number(is_today, Some(d) == m.selected)),
            );
        }
        grid = grid.push(r);
    }
    column![head, grid].spacing(4).into()
}

// ---------------------------------------------------------------- sidebar

pub fn sidebar(app: &App) -> Element<'_, Message> {
    let tint = app.settings.menu_color.is_none();
    let mini = mini_month(Mini {
        month: app.mini_month,
        selected: Some(app.cursor),
        today: app.today,
        week_numbers: app.settings.week_numbers,
        first_day: app.settings.first_day,
        marks: None,
        nav: Some((Message::MiniNav(-1), Message::MiniNav(1))),
        title_msg: None,
        on_pick: Box::new(|d| Message::GoTo(d, None)),
    });

    let mut cals = Column::new().spacing(2);
    cals = cals.push(
        row![
            text(tr("Calendars")).size(14),
            horizontal_space(),
            tooltip(
                button(text("+").size(16)).on_press(Message::OpenAddAccount).style(style::flat).padding([0, 8]),
                tr("Add an account"),
                tooltip::Position::Left
            ).padding(6).style(style::tooltip_style)
        ]
        .align_y(Alignment::Center),
    );
    for acct in &app.accounts {
        let label = if acct.kind == AccountKind::Local {
            acct.name.clone()
        } else {
            format!("{} · {}", acct.provider, acct.name)
        };
        let mut head = row![muted_text(label, 12).wrapping(Wrapping::None)].spacing(4).align_y(Alignment::Center);
        if let Some(err) = &acct.last_error {
            head = head.push(tooltip(
                text("⚠").size(12).font(style::SYMBOLS).style(|t: &Theme| text::Style {
                    color: Some(t.palette().danger),
                }),
                container(text(err.clone()).size(12)).padding(6).max_width(320).style(style::card),
                tooltip::Position::Bottom,
            ));
        }
        cals = cals.push(container(head).padding(iced::Padding { top: 8.0, bottom: 2.0, left: 0.0, right: 0.0 }));
        for c in app.calendars.iter().filter(|c| c.account_id == acct.id) {
            let id = c.id;
            let acct_id = acct.id;
            cals = cals.push(iced::widget::mouse_area(
                row![
                    button(Space::new(14, 14))
                        .on_press(Message::OpenColorPicker(ColorTarget::Calendar(id)))
                        .padding(0)
                        .style(style::swatch(app.shown_color(c.color), false)),
                    checkbox(c.name.clone(), c.visible)
                        .on_toggle(move |v| Message::ToggleCalendar(id, v))
                        .size(15)
                        .text_size(13)
                        .text_wrapping(Wrapping::None),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .on_right_press(Message::OpenCalForm(acct_id, Some(id))));
        }
    }

    // Color filter: colors that appear in the current view.
    let colors: BTreeSet<u32> = app
        .occurrences_between(app.range().0, app.range().1)
        .iter()
        .map(|o| o.color)
        .collect();
    let all_colors: BTreeSet<u32> = if app.color_filter.is_some() {
        let ctx = crate::recur::ColorCtx {
            calendars: &app.cal_map,
            local_colors: &app.local_colors,
        };
        let (a, b) = app.range();
        crate::recur::occurrences(&app.events, &ctx, a, b).iter().map(|o| app.shown_color(o.color)).collect()
    } else {
        colors
    };
    let mut filter = Row::new().spacing(6);
    for c in all_colors.iter().take(24) {
        filter = filter.push(
            button(Space::new(18, 18))
                .on_press(Message::ColorFilter(Some(*c)))
                .padding(0)
                .style(style::swatch(*c, app.color_filter == Some(*c))),
        );
    }
    let mut filter_col = column![row![
        text(tr("Filter by color")).size(14),
        horizontal_space(),
    ]
    .align_y(Alignment::Center)]
    .spacing(6);
    if app.color_filter.is_some() {
        filter_col = filter_col.push(
            button(text(tr("Show all colors")).size(12))
                .on_press(Message::ColorFilter(None))
                .style(button::text)
                .padding(0),
        );
    }
    filter_col = filter_col.push(filter.wrap());

    container(
        scrollable(column![mini, cals, filter_col].spacing(18).padding(iced::Padding {
            top: 10.0,
            right: 14.0,
            bottom: 10.0,
            left: 10.0,
        }))
        .height(Fill),
    )
    .width(270)
    .height(Fill)
    .style(move |t: &Theme| container::Style {
        background: tint.then(|| style::divider(t).scale_alpha(0.35).into()),
        ..Default::default()
    })
    .into()
}

// ---------------------------------------------------------------- chips

fn chip<'a>(app: &App, o: &Occurrence, show_time: bool) -> Element<'a, Message> {
    chip_on(app, o, show_time, None)
}

/// A chip; with `drag_from`, it can be dragged to another day (Month view).
fn chip_on<'a>(app: &App, o: &Occurrence, show_time: bool, drag_from: Option<NaiveDate>) -> Element<'a, Message> {
    let solid = o.all_day || o.start_date() != o.last_date();
    let label = if solid || !show_time {
        o.title.clone()
    } else {
        format!("{}  {}", app.fmt_time(o.start), o.title)
    };
    let content: Element<Message> = if solid {
        text(label).size(12).wrapping(Wrapping::None).into()
    } else {
        row![
            container(Space::new(7, 7)).style(style::color_box(o.color)),
            text(label).size(12).wrapping(Wrapping::None)
        ]
        .spacing(5)
        .align_y(Alignment::Center)
        .into()
    };
    let read_only = app.cal_map.get(&o.calendar_id).map(|c| c.read_only).unwrap_or(true);
    let b = button(content)
        .width(Fill)
        .height(19)
        .padding([1, 6])
        .clip(true)
        .style(style::chip(o.color, solid, o.declined));
    match drag_from {
        Some(d) if !read_only => mouse_area(b)
            .on_press(Message::MonthDragStart(o.clone(), d))
            .interaction(iced::mouse::Interaction::Grab)
            .into(),
        _ => b.on_press(Message::OpenOcc(o.clone())).into(),
    }
}

// ---------------------------------------------------------------- month

pub fn month_view(app: &App) -> Element<'_, Message> {
    responsive(move |size| {
        let (start, _) = app.range();
        let month = app.cursor.month();
        let wk = app.settings.week_numbers;
        let head_h = 26.0;
        let row_h = ((size.height - head_h) / 6.0).max(40.0);
        let max_chips = (((row_h - 30.0) / 21.0).floor().max(0.0)) as usize;

        let mut names = Row::new();
        if wk {
            names = names.push(muted_text(tr("Wk"), 11).width(34).align_x(Horizontal::Center));
        }
        for n in weekday_names(app.settings.first_day, size.width > 1000.0) {
            names = names.push(muted_text(n, 12).width(Fill).align_x(Horizontal::Center));
        }
        let mut grid = Column::new().push(container(names).height(head_h).align_y(Vertical::Center));

        for w in 0..6 {
            let rs = start + Duration::days(w * 7);
            let mut r = Row::new().height(Fill);
            if wk {
                let rsd = rs;
                r = r.push(
                    button(muted_text(row_week(rs, app.settings.first_day).to_string(), 11).align_x(Horizontal::Center).width(Fill))
                        .on_press(Message::GoTo(rsd, Some(ViewMode::Week)))
                        .width(34)
                        .padding([6, 0])
                        .style(style::flat),
                );
            }
            for i in 0..7 {
                let d = rs + Duration::days(i);
                let occs: Vec<&Occurrence> = app.occ.iter().filter(|o| o.covers(d)).collect();
                let is_today = d == app.today;
                let label = if d.day() == 1 {
                    d.lformat("%b %-d").to_string()
                } else {
                    d.day().to_string()
                };
                let num = button(text(label).size(12).align_x(Horizontal::Center))
                    .on_press(Message::GoTo(d, Some(ViewMode::Day)))
                    .padding([1, 7])
                    .style(style::day_number(is_today, false));
                let mut col = Column::new().spacing(2).push(num);
                let due: Vec<&crate::model::Task> = app.tasks.iter().filter(|t| t.due == Some(d) && !t.done && t.dirty != crate::model::Dirty::Deleted).collect();
                let total = occs.len() + due.len();
                let shown_tasks = due.len().min(max_chips.saturating_sub(1).max(if occs.is_empty() { max_chips } else { 0 }));
                for t in due.iter().take(shown_tasks) {
                    col = col.push(
                        button(style::sym_text(format!("☐ {}", t.title)).size(12).wrapping(Wrapping::None))
                            .on_press(Message::OpenTask(t.id))
                            .width(Fill)
                            .height(19)
                            .padding([1, 6])
                            .clip(true)
                            .style(style::flat),
                    );
                }
                let max_chips = max_chips.saturating_sub(shown_tasks);
                let total = total - shown_tasks;
                let shown = if total > max_chips { max_chips.saturating_sub(1) } else { total };
                for o in occs.iter().take(shown) {
                    col = col.push(chip_on(app, o, true, Some(d)));
                }
                if total > shown {
                    col = col.push(
                        button(muted_text(format!("+{} {}", total - shown, tr("more")), 11))
                            .on_press(Message::GoTo(d, Some(ViewMode::Day)))
                            .padding([0, 6])
                            .style(style::flat),
                    );
                }
                let cell = container(col)
                    .padding(3)
                    .width(Fill)
                    .height(Fill)
                    .clip(true)
                    .style(style::cell_drop(
                        is_today,
                        d == app.cursor && !is_today,
                        d.month() != month,
                        app.month_drag.as_ref().map(|(_, from, over)| *over == d && *over != *from).unwrap_or(false),
                    ));
                r = r.push(
                    mouse_area(cell)
                        .on_press(Message::SelectDate(d))
                        .on_enter(Message::MonthDragOver(d))
                        .on_release(Message::MonthDrop(d)),
                );
            }
            grid = grid.push(r);
        }
        container(grid).padding([0, 6]).into()
    })
    .into()
}

// ---------------------------------------------------------------- week / day

pub fn time_view(app: &App, ndays: i64) -> Element<'_, Message> {
    let start = if ndays == 1 { app.cursor } else { app.range().0 };
    let days: Vec<NaiveDate> = (0..ndays).map(|i| start + Duration::days(i)).collect();

    let mut head = Row::new().push(
        container(if app.settings.week_numbers {
            muted_text(format!("{} {}", tr("Wk"), iso_week(start + Duration::days(ndays / 2))), 11)
        } else {
            muted_text("", 11)
        })
        .width(GUTTER)
        .align_x(Horizontal::Center),
    );
    for d in &days {
        let is_today = *d == app.today;
        let fmt = if ndays == 1 { "%A" } else { "%a" };
        head = head.push(
            button(
                column![
                    muted_text(d.format(fmt).to_string(), 12),
                    text(d.day().to_string()).size(22).style(move |t: &Theme| text::Style {
                        color: is_today.then(|| t.palette().primary),
                    }),
                ]
                .align_x(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::GoTo(*d, Some(ViewMode::Day)))
            .width(Fill)
            .padding([4, 0])
            .style(style::flat),
        );
    }

    // All-day strip
    let long = |o: &Occurrence| o.all_day || (o.end - o.start) >= Duration::hours(24);
    let mut allday = Row::new().push(container(muted_text(tr("all-day"), 11)).width(GUTTER).padding([4, 6]));
    let mut max_rows = 0;
    for d in &days {
        let items: Vec<&Occurrence> = app.occ.iter().filter(|o| long(o) && o.covers(*d)).collect();
        max_rows = max_rows.max(items.len());
        let mut col = Column::new().spacing(2);
        for o in items {
            col = col.push(chip(app, o, false));
        }
        let dd = *d;
        allday = allday.push(
            mouse_area(container(col).width(Fill).padding(2).style(style::cell(false, false, false)))
                .on_press(Message::NewAllDay(dd)),
        );
    }
    let allday_h = (max_rows.max(1) as f32) * 21.0 + 6.0;
    let allday = container(allday).height(Length::Fixed(allday_h.min(140.0)));

    // Timed grid
    let timed: Vec<&Occurrence> = app.occ.iter().filter(|o| !long(o)).collect();
    let blocks = layout_blocks(&days, &timed, app);
    let now = Local::now();
    let grid = TimeGrid {
        days: days.clone(),
        blocks,
        today: app.today,
        now_min: (now.hour() * 60 + now.minute()) as f32,
        h24: app.settings.time_24h,
        work: app.settings.work_hours.then_some((app.settings.work_start, app.settings.work_end)),
    };
    let grid = scrollable(canvas(grid).width(Fill).height(Length::Fixed(HOUR_H * 24.0)))
        .id(app.grid_scroll.clone())
        .height(Fill);

    column![head, allday, grid].into()
}

// ---------------------------------------------------------------- year

pub fn year_view(app: &App) -> Element<'_, Message> {
    let mut marks = HashSet::new();
    for o in &app.occ {
        let mut d = o.start_date();
        while d <= o.last_date() {
            marks.insert(d);
            d += Duration::days(1);
        }
    }
    let marks = std::rc::Rc::new(marks);
    let year = app.cursor.year();
    let mut r = Row::new().spacing(28);
    for m in 1..=12u32 {
        let first = NaiveDate::from_ymd_opt(year, m, 1).unwrap();
        r = r.push(
            container(mini_month(Mini {
                month: first,
                selected: None,
                today: app.today,
                week_numbers: app.settings.week_numbers,
                first_day: app.settings.first_day,
                marks: Some(marks.clone()),
                nav: None,
                title_msg: Some(Message::GoTo(first, Some(ViewMode::Month))),
                on_pick: Box::new(|d| Message::GoTo(d, Some(ViewMode::Day))),
            }))
            .width(266),
        );
    }
    scrollable(container(r.wrap()).padding(20).center_x(Fill))
        .height(Fill)
        .into()
}

// ---------------------------------------------------------------- list

fn occ_row<'a>(app: &'a App, o: &Occurrence, msg: Message, extra: Option<String>) -> Element<'a, Message> {
    let when = if o.all_day {
        tr("All day").to_string()
    } else {
        format!("{} – {}", app.fmt_time(o.start), app.fmt_time(o.end))
    };
    let declined = o.declined;
    let mut info = column![
        text(o.title.clone()).size(15).style(move |t: &Theme| text::Style {
            color: Some(if declined { style::muted(t) } else { t.palette().text })
        })
    ]
    .spacing(2);
    let mut sub = vec![];
    if !o.location.is_empty() {
        sub.push(o.location.clone());
    }
    if let Some(c) = app.cal_map.get(&o.calendar_id) {
        sub.push(c.name.clone());
    }
    if let Some(e) = extra {
        sub.insert(0, e);
    }
    if !sub.is_empty() {
        info = info.push(muted_text(sub.join("  ·  "), 12));
    }
    button(
        row![
            container(Space::new(4, 38)).style(style::color_box(o.color)),
            muted_text(when, 13).width(150),
            info,
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .on_press(msg)
    .width(Fill)
    .padding([6, 10])
    .style(style::flat)
    .into()
}

fn day_heading<'a>(app: &App, d: NaiveDate) -> Element<'a, Message> {
    let mut label = if d == app.today {
        format!("{} · {}", tr("Today"), d.lformat("%A, %B %-d"))
    } else if d == app.today + Duration::days(1) {
        format!("{} · {}", tr("Tomorrow"), d.lformat("%A, %B %-d"))
    } else {
        d.lformat("%A, %B %-d, %Y").to_string()
    };
    if app.settings.week_numbers {
        label.push_str(&format!("  ·  {} {}", tr("Week"), iso_week(d)));
    }
    let is_today = d == app.today;
    let dd = d;
    button(text(label).size(14).style(move |t: &Theme| text::Style {
        color: is_today.then(|| t.palette().primary),
    }))
    .on_press(Message::GoTo(dd, Some(ViewMode::Day)))
    .padding(iced::Padding { top: 14.0, bottom: 4.0, left: 10.0, right: 10.0 })
    .style(button::text)
    .into()
}

pub fn list_view(app: &App) -> Element<'_, Message> {
    let (a, b) = app.range();
    let mut col = Column::new().spacing(2).padding([8, 24]).max_width(900);
    let mut d = a;
    let mut any = false;
    while d <= b {
        let items: Vec<&Occurrence> = app.occ.iter().filter(|o| o.covers(d)).collect();
        if !items.is_empty() {
            any = true;
            col = col.push(day_heading(app, d));
            for o in items {
                col = col.push(occ_row(app, o, Message::OpenOcc(o.clone()), None));
            }
        }
        d += Duration::days(1);
    }
    if !any {
        col = col.push(container(muted_text(tr("No events in this period."), 15)).padding(30));
    }
    col = col.push(
        container(button(text(tr("Show more")).size(14)).on_press(Message::ListMore).style(button::secondary))
            .padding(20)
            .center_x(Fill),
    );
    scrollable(container(col).center_x(Fill)).height(Fill).into()
}

// ---------------------------------------------------------------- search

pub fn search_results(app: &App) -> Element<'_, Message> {
    let q = app.search.trim().to_lowercase();
    let mut hits: Vec<&crate::model::Event> = app
        .events
        .iter()
        .filter(|e| e.dirty != crate::model::Dirty::Deleted && !e.cancelled)
        .filter(|e| app.cal_map.get(&e.calendar_id).map(|c| c.visible).unwrap_or(false))
        .filter(|e| {
            e.summary.to_lowercase().contains(&q)
                || e.location.to_lowercase().contains(&q)
                || e.description.to_lowercase().contains(&q)
                || e.attendees.iter().any(|a| a.email.to_lowercase().contains(&q) || a.name.to_lowercase().contains(&q))
        })
        .collect();
    let now = chrono::Utc::now();
    hits.sort_by_key(|e| {
        let upcoming = e.end >= now || !e.rrule.is_empty();
        (!upcoming, if upcoming { e.start.timestamp() } else { -e.start.timestamp() })
    });
    let mut col = Column::new()
        .spacing(2)
        .padding([8, 24])
        .max_width(900)
        .push(container(muted_text(format!("{} {} “{}”", hits.len(), tr("results for"), app.search.trim()), 14)).padding([10, 10]));
    let ctx = crate::recur::ColorCtx {
        calendars: &app.cal_map,
        local_colors: &app.local_colors,
    };
    for e in hits.into_iter().take(300) {
        let (start, end) = if e.all_day {
            (crate::model::local_midnight(e.start.date_naive()), crate::model::local_midnight(e.end.date_naive()))
        } else {
            (e.start.with_timezone(&Local), e.end.with_timezone(&Local))
        };
        let o = Occurrence {
            event_id: e.id,
            calendar_id: e.calendar_id,
            start,
            end,
            all_day: e.all_day,
            title: if e.summary.is_empty() { "(No title)".into() } else { e.summary.clone() },
            location: e.location.clone(),
            color: ctx.color_of(e),
            recurring: !e.rrule.is_empty(),
            orig_start: e.start,
            declined: false,
        };
        let date = format!(
            "{}{}",
            start.lformat("%a, %b %-d, %Y"),
            if e.rrule.is_empty() { String::new() } else { format!(" · {}", tr("repeats")) }
        );
        col = col.push(occ_row(app, &o, Message::OpenEvent(e.id), Some(date)));
    }
    scrollable(container(col).center_x(Fill)).height(Fill).into()
}

// ---------------------------------------------------------------- status bar

pub fn status_bar(app: &App) -> Element<'_, Message> {
    let mut r = row![muted_text(app.status.clone(), 12)].spacing(16).align_y(Alignment::Center);
    if let Some(u) = app.undo.last() {
        r = r.push(
            button(text(format!("{} {}", tr("Undo"), u.label)).size(12))
                .on_press(Message::Undo)
                .style(button::text)
                .padding(0),
        );
    }
    r = r.push(horizontal_space());
    if app.store.has_dirty() {
        r = r.push(muted_text(tr("Changes waiting to sync"), 12));
    }
    if let Some(c) = app.color_filter {
        r = r.push(
            row![
                container(Space::new(10, 10)).style(style::color_box(c)),
                button(text(tr("Color filter on — clear")).size(12))
                    .on_press(Message::ColorFilter(None))
                    .style(button::text)
                    .padding(0)
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    r = r.push(muted_text(
        format!(
            "{}: {}{}",
            tr("Today"),
            app.today.lformat("%a, %b %-d"),
            if app.settings.week_numbers { format!(" · {} {}", tr("Week"), iso_week(app.today)) } else { String::new() }
        ),
        12,
    ));
    container(r).padding([4, 12]).width(Fill).into()
}

// ---------------------------------------------------------------- tasks

pub fn tasks_view(app: &App) -> Element<'_, Message> {
    use crate::model::Task;
    let choices = app.task_list_choices();
    let selected = choices.iter().find(|c| Some(c.id) == app.task_list).cloned();
    let mut col = Column::new().spacing(6).padding([12, 24]).max_width(820);
    col = col.push(
        row![
            iced::widget::pick_list(choices, selected, Message::TaskListPick).width(320),
            horizontal_space(),
            checkbox(tr("Show completed"), app.show_done).on_toggle(Message::TaskShowDone).text_size(13),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    );
    if let Some(list) = app.task_list {
        if let Some(e) = app.task_error(list) {
            col = col.push(text(e).size(13).style(|t: &Theme| text::Style { color: Some(t.palette().danger) }));
        }
    }
    col = col.push(
        text_input(tr("Add a task and press Enter"), &app.new_task)
            .on_input(Message::TaskNewInput)
            .on_submit(Message::TaskAdd)
            .padding(10)
            .size(15),
    );
    let items: Vec<&Task> = app
        .tasks
        .iter()
        .filter(|t| Some(t.list_id) == app.task_list && t.dirty != crate::model::Dirty::Deleted)
        .collect();
    let today = app.today;
    let row_for = |t: &Task| -> Element<'_, Message> {
        let id = t.id;
        let overdue = !t.done && t.due.map(|d| d < today).unwrap_or(false);
        let due = t.due.map(|d| {
            if d == today {
                tr("Today").to_string()
            } else if d == today + Duration::days(1) {
                tr("Tomorrow").to_string()
            } else {
                d.lformat("%a, %b %-d").to_string()
            }
        });
        let done = t.done;
        let mut info = column![text(t.title.clone()).size(15).style(move |th: &Theme| text::Style {
            color: Some(if done { style::muted(th) } else { th.palette().text })
        })]
        .spacing(2);
        let mut sub = vec![];
        if let Some(d) = due {
            sub.push(d);
        }
        if !t.notes.is_empty() {
            sub.push(t.notes.lines().next().unwrap_or("").chars().take(80).collect());
        }
        if !sub.is_empty() {
            info = info.push(text(sub.join("  ·  ")).size(12).style(move |th: &Theme| text::Style {
                color: Some(if overdue { th.palette().danger } else { style::muted(th) }),
            }));
        }
        row![
            checkbox("", t.done).on_toggle(move |b| Message::TaskToggle(id, b)).size(18),
            button(info).on_press(Message::OpenTask(id)).width(Fill).padding([4, 6]).style(style::flat),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
    };
    let mut open: Vec<&Task> = items.iter().copied().filter(|t| !t.done).collect();
    open.sort_by_key(|t| (t.due.is_none(), t.due, t.title.to_lowercase()));
    let groups: [(&str, Box<dyn Fn(&Task) -> bool>); 4] = [
        (tr("Overdue"), Box::new(move |t: &Task| t.due.map(|d| d < today).unwrap_or(false))),
        (tr("Today"), Box::new(move |t: &Task| t.due == Some(today))),
        (tr("Upcoming"), Box::new(move |t: &Task| t.due.map(|d| d > today).unwrap_or(false))),
        (tr("No date"), Box::new(|t: &Task| t.due.is_none())),
    ];
    for (name, f) in groups.iter() {
        let g: Vec<&&Task> = open.iter().filter(|t| f(t)).collect();
        if g.is_empty() {
            continue;
        }
        col = col.push(container(muted_text(*name, 13)).padding(iced::Padding { top: 12.0, ..Default::default() }));
        for t in g {
            col = col.push(row_for(t));
        }
    }
    if open.is_empty() {
        col = col.push(container(muted_text(tr("Nothing to do here. Add a task above."), 14)).padding(20));
    }
    if app.show_done {
        let mut done: Vec<&Task> = items.iter().copied().filter(|t| t.done).collect();
        done.sort_by_key(|t| std::cmp::Reverse(t.completed));
        if !done.is_empty() {
            col = col.push(container(muted_text(tr("Completed"), 13)).padding(iced::Padding { top: 12.0, ..Default::default() }));
            for t in done.into_iter().take(200) {
                col = col.push(row_for(t));
            }
        }
    }
    scrollable(container(col).center_x(Fill)).height(Fill).into()
}

// ---------------------------------------------------------------- notes

/// Sticky notes: a board of colored cards you type straight into.
pub fn notes_view(app: &App) -> Element<'_, Message> {
    let mut bar = row![
        button(text(format!("+  {}", tr("New note"))).size(14)).on_press(Message::NoteAdd).style(button::primary),
        horizontal_space(),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if app.deleted_note.is_some() {
        bar = bar.push(button(text(tr("Undo delete")).size(14)).on_press(Message::NoteUndo).style(button::secondary));
    }
    bar = bar.push(
        style::sym_text(tr("Notes also show on your desktop: right-click the desktop → Add Widgets → \"Calvista Notes\"."))
            .size(12)
            .style(|t: &Theme| text::Style { color: Some(style::muted(t)) }),
    );

    let body: Element<Message> = if app.notes.is_empty() {
        container(
            column![
                text(tr("No sticky notes yet")).size(18),
                text(tr("Jot down reminders, phone numbers or to-dos. They're saved as you type."))
                    .size(13)
                    .style(|t: &Theme| text::Style { color: Some(style::muted(t)) }),
                button(text(format!("+  {}", tr("New note"))).size(14)).on_press(Message::NoteAdd).style(button::primary),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .center(Fill)
        .into()
    } else {
        let mut board = Row::new().spacing(14);
        for n in &app.notes {
            if let Some(content) = app.note_editors.get(&n.id) {
                board = board.push(note_card(n, content));
            }
        }
        scrollable(container(board.wrap()).padding([4, 2])).height(Fill).into()
    };
    container(column![bar, body].spacing(14)).padding(16).width(Fill).height(Fill).into()
}

fn note_card<'a>(n: &'a crate::model::Note, content: &'a iced::widget::text_editor::Content) -> Element<'a, Message> {
    let id = n.id;
    let ink = iced::Color::from_rgb8(0x2b, 0x2b, 0x2b);
    let paper = n.color;
    let mut dots = Row::new().spacing(5).align_y(Alignment::Center);
    for c in crate::model::NOTE_COLORS {
        let selected = c == n.color;
        dots = dots.push(
            button(Space::new(14, 14))
                .on_press(Message::NoteSetColor(id, c))
                .padding(0)
                .style(move |_: &Theme, st: button::Status| button::Style {
                    background: Some(style::rgb(c).into()),
                    border: iced::Border {
                        width: if selected || matches!(st, button::Status::Hovered) { 2.0 } else { 1.0 },
                        color: iced::Color::from_rgba8(0, 0, 0, if selected { 0.55 } else { 0.25 }),
                        radius: 7.0.into(),
                    },
                    ..Default::default()
                }),
        );
    }
    let small = move |label: &'static str, msg: Message, tip: &'static str| -> Element<'a, Message> {
        tooltip(
            button(text(label).size(14).color(ink).font(style::SYMBOLS)).on_press(msg).padding([0, 6]).style(|_: &Theme, st: button::Status| button::Style {
                background: matches!(st, button::Status::Hovered).then(|| iced::Color::from_rgba8(0, 0, 0, 0.08).into()),
                border: iced::border::rounded(4),
                ..Default::default()
            }),
            text(tr(tip)).size(12),
            tooltip::Position::Bottom,
        )
        .padding(6)
        .style(style::tooltip_style)
        .into()
    };
    let mut head = row![dots, horizontal_space()].spacing(4).align_y(Alignment::Center);
    if on_kde() {
        head = head.push(small("❐", Message::NoteToDesktop(id), "Put on the desktop as its own sticky note"));
    }
    let head = head
        .push(small(if n.pinned { "★" } else { "☆" }, Message::NoteTogglePin(id), if n.pinned { "Unpin" } else { "Pin to the top" }))
        .push(small("×", Message::NoteRemove(id), "Delete note"));
    let editor = iced::widget::text_editor(content)
        .placeholder(tr("Write a note…"))
        .on_action(move |a| Message::NoteEdit(id, a))
        .height(Fill)
        .size(15)
        .padding(2)
        .style(move |_: &Theme, _| iced::widget::text_editor::Style {
            background: iced::Color::TRANSPARENT.into(),
            border: iced::Border::default(),
            icon: ink,
            placeholder: iced::Color::from_rgba8(0, 0, 0, 0.4),
            value: ink,
            selection: iced::Color::from_rgba8(0, 0, 0, 0.15),
        });
    container(column![head, editor].spacing(6))
        .width(240)
        .height(210)
        .padding(10)
        .style(move |_: &Theme| container::Style {
            background: Some(style::rgb(paper).into()),
            border: iced::Border { width: 0.0, color: iced::Color::TRANSPARENT, radius: 4.0.into() },
            shadow: iced::Shadow {
                color: iced::Color::from_rgba8(0, 0, 0, 0.22),
                offset: iced::Vector::new(0.0, 2.0),
                blur_radius: 6.0,
            },
            text_color: Some(ink),
        })
        .into()
}


/// KDE Plasma, where notes can go on the desktop as widgets.
fn on_kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").map(|d| d.to_ascii_uppercase().contains("KDE")).unwrap_or(false)
}
