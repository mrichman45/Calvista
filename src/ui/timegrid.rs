//! Hour grid for the Day and Week views, drawn on a canvas.

use super::style;
use super::views::{GUTTER, HOUR_H};
use crate::app::{App, Message};
use crate::model::{local_midnight, Occurrence};
use chrono::{Datelike, Duration, NaiveDate, NaiveTime};
use iced::mouse;
use iced::widget::canvas::{self, event, Frame, Geometry, Path, Stroke, Text};
use iced::{alignment, Color, Point, Rectangle, Renderer, Size, Theme};

#[derive(Debug, Clone)]
pub struct Block {
    pub day: usize,
    pub top: f32,
    pub bottom: f32,
    pub col: usize,
    pub cols: usize,
    pub title: String,
    pub sub: String,
    pub occ: Occurrence,
}

pub fn layout_blocks(days: &[NaiveDate], occs: &[&Occurrence], app: &App) -> Vec<Block> {
    let mut out = Vec::new();
    for (di, d) in days.iter().enumerate() {
        let day_start = local_midnight(*d);
        let day_end = local_midnight(*d + Duration::days(1));
        let mut segs: Vec<Block> = occs
            .iter()
            .filter(|o| o.start < day_end && (o.end > day_start || (o.end == o.start && o.start >= day_start)))
            .map(|o| {
                let s = o.start.max(day_start);
                let e = o.end.min(day_end);
                let top = (s - day_start).num_minutes() as f32;
                let bottom = ((e - day_start).num_minutes() as f32).max(top + 15.0);
                let mut sub = format!("{} – {}", app.fmt_time(o.start), app.fmt_time(o.end));
                if !o.location.is_empty() {
                    sub.push_str(&format!(" · {}", o.location));
                }
                Block {
                    day: di,
                    top,
                    bottom,
                    col: 0,
                    cols: 1,
                    title: o.title.clone(),
                    sub,
                    occ: (*o).clone(),
                }
            })
            .collect();
        segs.sort_by(|a, b| a.top.partial_cmp(&b.top).unwrap().then(b.bottom.partial_cmp(&a.bottom).unwrap()));
        // Group overlapping blocks into clusters and give each a column.
        let mut i = 0;
        while i < segs.len() {
            let mut j = i;
            let mut cluster_end = segs[i].bottom;
            let mut col_ends: Vec<f32> = Vec::new();
            while j < segs.len() && (j == i || segs[j].top < cluster_end) {
                let col = match col_ends.iter().position(|end| *end <= segs[j].top) {
                    Some(c) => {
                        col_ends[c] = segs[j].bottom;
                        c
                    }
                    None => {
                        col_ends.push(segs[j].bottom);
                        col_ends.len() - 1
                    }
                };
                segs[j].col = col;
                cluster_end = cluster_end.max(segs[j].bottom);
                j += 1;
            }
            for s in &mut segs[i..j] {
                s.cols = col_ends.len();
            }
            i = j;
        }
        out.extend(segs);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DragMode {
    Move,
    Resize,
}

#[derive(Debug, Clone, Copy)]
pub struct Drag {
    idx: usize,
    mode: DragMode,
    origin: Point,
    day: usize,
    top: f32,
    bottom: f32,
    moved: bool,
}

const SNAP: f32 = 15.0;

pub struct TimeGrid {
    pub days: Vec<NaiveDate>,
    pub blocks: Vec<Block>,
    pub today: NaiveDate,
    pub now_min: f32,
    pub h24: bool,
    /// Working hours (start, end); the rest, and weekends, are shaded.
    pub work: Option<(u32, u32)>,
}

impl TimeGrid {
    fn col_w(&self, width: f32) -> f32 {
        ((width - GUTTER) / self.days.len() as f32).max(1.0)
    }
    fn rect(&self, b: &Block, width: f32) -> Rectangle {
        let cw = self.col_w(width);
        let w = cw / b.cols as f32;
        let x = GUTTER + b.day as f32 * cw + b.col as f32 * w + 1.5;
        let y = b.top / 60.0 * HOUR_H + 1.0;
        let h = ((b.bottom - b.top) / 60.0 * HOUR_H - 2.0).max(16.0);
        Rectangle::new(Point::new(x, y), Size::new((w - 3.0).max(4.0), h))
    }
    fn hit(&self, p: Point, width: f32) -> Option<&Block> {
        self.blocks.iter().rev().find(|b| self.rect(b, width).contains(p))
    }
}

impl canvas::Program<Message> for TimeGrid {
    type State = Option<Drag>;

    fn update(
        &self,
        state: &mut Option<Drag>,
        event: canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> (event::Status, Option<Message>) {
        let cw = self.col_w(bounds.width);
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(p) = cursor.position_in(bounds) else { return (event::Status::Ignored, None) };
                if p.x < GUTTER {
                    return (event::Status::Ignored, None);
                }
                if let Some((idx, b)) = self.blocks.iter().enumerate().rev().find(|(_, b)| self.rect(b, bounds.width).contains(p)) {
                    let r = self.rect(b, bounds.width);
                    let mode = if p.y > r.y + r.height - 7.0 && !b.occ.all_day { DragMode::Resize } else { DragMode::Move };
                    *state = Some(Drag { idx, mode, origin: p, day: b.day, top: b.top, bottom: b.bottom, moved: false });
                    return (event::Status::Captured, None);
                }
                let di = ((p.x - GUTTER) / cw) as usize;
                if let Some(d) = self.days.get(di) {
                    let mins = ((p.y / HOUR_H * 60.0) / 30.0).floor() as u32 * 30;
                    let mins = mins.min(23 * 60 + 30);
                    let t = NaiveTime::from_hms_opt(mins / 60, mins % 60, 0).unwrap();
                    return (event::Status::Captured, Some(Message::NewEvent(Some(d.and_time(t)))));
                }
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(d) = state.as_mut() {
                    let Some(p) = cursor.position_in(bounds).or_else(|| cursor.position().map(|q| Point::new(q.x - bounds.x, q.y - bounds.y))) else {
                        return (event::Status::Captured, None);
                    };
                    let b = &self.blocks[d.idx];
                    let dy_min = ((p.y - d.origin.y) / HOUR_H * 60.0 / SNAP).round() * SNAP;
                    if (p.y - d.origin.y).abs() > 5.0 || (p.x - d.origin.x).abs() > 5.0 {
                        d.moved = true;
                    }
                    match d.mode {
                        DragMode::Move => {
                            let len = b.bottom - b.top;
                            let top = (b.top + dy_min).clamp(0.0, 24.0 * 60.0 - len.min(24.0 * 60.0));
                            d.top = top;
                            d.bottom = top + len;
                            let col = ((p.x - GUTTER) / cw).floor().max(0.0) as usize;
                            d.day = col.min(self.days.len().saturating_sub(1));
                        }
                        DragMode::Resize => {
                            d.bottom = (b.bottom + dy_min).clamp(b.top + SNAP, 24.0 * 60.0);
                        }
                    }
                    return (event::Status::Captured, None);
                }
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(d) = state.take() {
                    let b = &self.blocks[d.idx];
                    if !d.moved {
                        return (event::Status::Captured, Some(Message::OpenOcc(b.occ.clone())));
                    }
                    if d.day == b.day && d.top == b.top && d.bottom == b.bottom {
                        return (event::Status::Captured, None);
                    }
                    // Shift the whole occurrence by the drag, keeping parts that
                    // fall outside this day (events crossing midnight) intact.
                    let day_shift = d.day as i64 - b.day as i64;
                    let start_shift = Duration::days(day_shift) + Duration::minutes((d.top - b.top) as i64);
                    let end_shift = Duration::days(day_shift) + Duration::minutes((d.bottom - b.bottom) as i64);
                    let s = (b.occ.start + start_shift).naive_local();
                    let e = (b.occ.end + end_shift).naive_local();
                    return (event::Status::Captured, Some(Message::MoveOcc(b.occ.clone(), s, e)));
                }
            }
            _ => {}
        }
        (event::Status::Ignored, None)
    }

    fn draw(&self, state: &Option<Drag>, renderer: &Renderer, theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let cw = self.col_w(w);
        let line = style::divider(theme);
        let faint = Color { a: line.a * 0.5, ..line };
        let muted = style::muted(theme);
        let pal = theme.palette();

        // Outside working hours
        if let Some((ws, we)) = self.work {
            let shade = if style::is_dark(theme) { Color::from_rgba(0.0, 0.0, 0.0, 0.28) } else { Color::from_rgba(0.0, 0.0, 0.1, 0.07) };
            for (i, d) in self.days.iter().enumerate() {
                let x = GUTTER + i as f32 * cw;
                if d.weekday().num_days_from_monday() >= 5 {
                    f.fill_rectangle(Point::new(x, 0.0), Size::new(cw, HOUR_H * 24.0), shade);
                } else {
                    f.fill_rectangle(Point::new(x, 0.0), Size::new(cw, ws as f32 * HOUR_H), shade);
                    f.fill_rectangle(Point::new(x, we as f32 * HOUR_H), Size::new(cw, (24 - we) as f32 * HOUR_H), shade);
                }
            }
        }
        // Today's column tint
        if let Some(i) = self.days.iter().position(|d| *d == self.today) {
            f.fill_rectangle(
                Point::new(GUTTER + i as f32 * cw, 0.0),
                Size::new(cw, HOUR_H * 24.0),
                Color { a: if style::is_dark(theme) { 0.03 } else { 0.05 }, ..pal.primary },
            );
        }
        for h in 0..24 {
            let y = h as f32 * HOUR_H;
            f.stroke(
                &Path::line(Point::new(GUTTER - 6.0, y), Point::new(w, y)),
                Stroke::default().with_color(line).with_width(1.0),
            );
            f.stroke(
                &Path::line(Point::new(GUTTER, y + HOUR_H / 2.0), Point::new(w, y + HOUR_H / 2.0)),
                Stroke::default().with_color(faint).with_width(1.0),
            );
            if h > 0 {
                let label = if self.h24 {
                    format!("{h:02}:00")
                } else {
                    match h {
                        12 => "12 PM".to_string(),
                        h if h > 12 => format!("{} PM", h - 12),
                        h => format!("{h} AM"),
                    }
                };
                f.fill_text(Text {
                    content: label,
                    position: Point::new(GUTTER - 10.0, y),
                    color: muted,
                    size: 11.0.into(),
                    horizontal_alignment: alignment::Horizontal::Right,
                    vertical_alignment: alignment::Vertical::Center,
                    ..Text::default()
                });
            }
        }
        for i in 0..=self.days.len() {
            let x = GUTTER + i as f32 * cw;
            f.stroke(
                &Path::line(Point::new(x, 0.0), Point::new(x, HOUR_H * 24.0)),
                Stroke::default().with_color(line).with_width(1.0),
            );
        }

        for (i, b) in self.blocks.iter().enumerate() {
            let mut r = self.rect(b, w);
            if let Some(d) = state.filter(|d| d.idx == i && d.moved) {
                // Show where the event will land while dragging.
                let mut moved = b.clone();
                moved.day = d.day;
                moved.top = d.top;
                moved.bottom = d.bottom;
                moved.col = 0;
                moved.cols = 1;
                f.fill(
                    &Path::rounded_rectangle(r.position(), r.size(), 4.0.into()),
                    style::rgba(b.occ.color, 0.25),
                );
                r = self.rect(&moved, w);
            }
            let c = b.occ.color;
            let alpha = if b.occ.declined { 0.45 } else { 0.9 };
            f.fill(
                &Path::rounded_rectangle(r.position(), r.size(), 4.0.into()),
                style::rgba(c, alpha),
            );
            f.fill_rectangle(r.position(), Size::new(3.0, r.height), style::darker(c));
            let fg = style::on_color(c);
            let font_size = 12.0;
            f.with_clip(Rectangle::new(Point::new(r.x + 6.0, r.y + 1.0), Size::new((r.width - 8.0).max(1.0), (r.height - 2.0).max(1.0))), |f| {
                f.fill_text(Text {
                    content: b.title.clone(),
                    position: Point::new(0.0, 2.0),
                    color: fg,
                    size: font_size.into(),
                    font: iced::Font {
                        weight: iced::font::Weight::Semibold,
                        ..Default::default()
                    },
                    ..Text::default()
                });
                if r.height > 32.0 {
                    f.fill_text(Text {
                        content: b.sub.clone(),
                        position: Point::new(0.0, 18.0),
                        color: Color { a: 0.85, ..fg },
                        size: 11.0.into(),
                        ..Text::default()
                    });
                }
            });
        }

        if let Some(i) = self.days.iter().position(|d| *d == self.today) {
            let y = self.now_min / 60.0 * HOUR_H;
            let x0 = GUTTER + i as f32 * cw;
            f.stroke(
                &Path::line(Point::new(x0, y), Point::new(x0 + cw, y)),
                Stroke::default().with_color(pal.danger).with_width(2.0),
            );
            f.fill(&Path::circle(Point::new(x0, y), 5.0), pal.danger);
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, state: &Option<Drag>, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if let Some(d) = state {
            return if d.mode == DragMode::Resize { mouse::Interaction::ResizingVertically } else { mouse::Interaction::Grabbing };
        }
        if let Some(p) = cursor.position_in(bounds) {
            if let Some(b) = self.hit(p, bounds.width) {
                let r = self.rect(b, bounds.width);
                if p.y > r.y + r.height - 7.0 {
                    return mouse::Interaction::ResizingVertically;
                }
            }
        }
        match cursor.position_in(bounds) {
            Some(p) if self.hit(p, bounds.width).is_some() => mouse::Interaction::Pointer,
            Some(p) if p.x >= GUTTER => mouse::Interaction::Crosshair,
            _ => mouse::Interaction::default(),
        }
    }
}
