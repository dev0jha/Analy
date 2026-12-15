// Style adapted from github.com/xonoxc/mono (Nord palette, htop-style panels):
// header bar, big bucket chart left, Applications/Stats/Trend right, Now bottom-left.
use crate::analytics::{fmt_dur, RangeKind, Summary};
use crate::collector::display_name;
use crate::skills::SkillsReport;
use chrono::{Datelike, Local, NaiveDate, Timelike};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Cell, Paragraph, Row, Sparkline, SparklineBar, Table, Wrap,
};
use ratatui::Frame;
use std::time::Instant;

pub const PRIMARY: Color = Color::Rgb(136, 192, 208);
pub const ACCENT: Color = Color::Rgb(235, 203, 139);
pub const MUTED: Color = Color::Rgb(120, 128, 140);
pub const TEXT: Color = Color::Rgb(236, 239, 244);
pub const SURFACE: Color = Color::Rgb(59, 66, 82);
pub const ACTIVE: Color = Color::Rgb(163, 190, 140);
const APP_PALETTE: [Color; 6] = [
    Color::Rgb(163, 190, 140),
    Color::Rgb(136, 192, 208),
    Color::Rgb(180, 142, 173),
    Color::Rgb(208, 135, 112),
    Color::Rgb(143, 188, 187),
    Color::Rgb(191, 97, 106),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Dashboard,
    Analytics,
    Skills,
}

pub struct App {
    pub view: View,
    pub kind: RangeKind,
    pub ref_date: NaiveDate,
    pub input: String,
    pub input_active: bool,
    pub show_help: bool,
    pub summary: Summary,
    pub buckets: Vec<(String, i64)>,
    pub trend_buckets: Vec<(String, i64)>,
    pub skills: SkillsReport,
    pub foreground: String,
    pub foreground_exe: String,
    pub foreground_since: Option<Instant>,
    pub ticks: u64,
    pub message: String,
}

pub fn app_color(name: &str) -> Color {
    let hash = name
        .bytes()
        .fold(0_u64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u64));
    APP_PALETTE[(hash as usize) % APP_PALETTE.len()]
}

fn app_label(exe_name: &str, exe_path: &str) -> String {
    let p = exe_path.to_lowercase();
    let n = exe_name.to_lowercase();
    if n == "chrome.exe" && p.contains("\\helium\\") {
        return "Helium".to_string();
    }
    display_name(exe_name)
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    if max <= 2 {
        return text.chars().take(max).collect();
    }
    let mut s: String = text.chars().take(max - 2).collect();
    s.push_str("..");
    s
}

fn panel(f: &mut Frame, area: Rect, title: Line<'static>, border: Color) -> Rect {
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border));
    let inner = block.inner(area);
    f.render_widget(block, area);
    inner
}

fn panel_title(name: &str, accent_text: Option<String>) -> Line<'static> {
    let mut spans = vec![Span::styled(
        format!(" {name} "),
        Style::default().fg(MUTED).add_modifier(Modifier::BOLD),
    )];
    if let Some(t) = accent_text {
        spans.push(Span::styled(t, Style::default().fg(ACCENT)));
    }
    Line::from(spans)
}

/// Index of the bucket containing today, if the selected period contains today.
fn today_bucket(app: &App) -> Option<usize> {
    let today = Local::now().date_naive();
    match app.kind {
        RangeKind::Day => (app.ref_date == today).then(|| Local::now().hour() as usize),
        RangeKind::Week => {
            let dow = app.ref_date.weekday().num_days_from_monday() as i64;
            let mon = app.ref_date - chrono::Duration::days(dow);
            let idx = (today - mon).num_days();
            (0..7).contains(&idx).then_some(idx as usize)
        }
        RangeKind::Month => (app.ref_date.year() == today.year()
            && app.ref_date.month() == today.month())
        .then_some((today.day() - 1) as usize),
    }
}

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    if area.width < 72 || area.height < 18 {
        let msg = Paragraph::new("Analy needs at least 72x18 to render cleanly.")
            .style(Style::default().fg(MUTED))
            .block(
                Block::default()
                    .title(" Analy ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(MUTED)),
            );
        f.render_widget(msg, area);
        return;
    }

    let outer = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(12),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(f, outer[0], app);
    match app.view {
        View::Skills => draw_skills(f, app, outer[1]),
        _ => draw_dashboard(f, app, outer[1]),
    }
    render_footer(f, outer[2], app);

    if app.show_help {
        let help = "Commands:\n  /analytics day|week|month\n  /skills\n  /dashboard\n  /day /week /month\n  /prev /next /today\n  /help /quit\nKeys: 1/2/3 view, h/l period, g today, r refresh, q quit";
        let inner = panel(f, outer[1], panel_title("Help", None), ACCENT);
        f.render_widget(Paragraph::new(help).wrap(Wrap { trim: true }), inner);
    }
}

fn render_header(f: &mut Frame, area: Rect, app: &App) {
    let s = &app.summary;
    let (from, _) = app.kind.bounds(app.ref_date);
    let is_today = app.kind == RangeKind::Day && app.ref_date == Local::now().date_naive();
    let title = if is_today { "Today".to_string() } else { format!("{} {}", app.kind.label(), &from[..10]) };
    let line = Line::from(vec![
        Span::styled(
            title,
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  |  ", Style::default().fg(MUTED)),
        Span::styled(
            format!("{}", fmt_dur(s.total_secs)),
            Style::default().fg(PRIMARY).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  |  ", Style::default().fg(MUTED)),
        Span::styled(
            format!("Apps {}", s.distinct_apps),
            Style::default().fg(MUTED),
        ),
        Span::styled("  |  ", Style::default().fg(MUTED)),
        Span::styled(
            format!("Skills {} loaded", app.skills.loaded.len()),
            Style::default().fg(ACCENT),
        ),
    ]);
    let header = Paragraph::new(line).block(
        Block::default()
            .title(Line::from(Span::styled(
                " Analy ",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(MUTED)),
    );
    f.render_widget(header, area);
}

fn draw_dashboard(f: &mut Frame, app: &App, area: Rect) {
    let chart_name = match app.kind {
        RangeKind::Day => "Hourly",
        RangeKind::Week => "Weekly",
        RangeKind::Month => "Monthly",
    };
    let focused = app.view == View::Analytics;
    if area.width >= 100 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(64), Constraint::Percentage(36)])
            .split(area);
        let left = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(10), Constraint::Length(5)])
            .split(cols[0]);
        render_chart(f, left[0], app, chart_name, focused);
        render_now(f, left[1], app);
        render_right(f, cols[1], app);
    } else {
        let stack = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Min(10),
                Constraint::Length(5),
                Constraint::Min(7),
            ])
            .split(area);
        render_chart(f, stack[0], app, chart_name, focused);
        render_now(f, stack[1], app);
        render_right(f, stack[2], app);
    }
}

fn render_right(f: &mut Frame, area: Rect, app: &App) {
    let stack = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(55),
            Constraint::Length(5),
            Constraint::Min(0),
        ])
        .split(area);
    render_apps(f, stack[0], app);
    render_stats(f, stack[1], app);
    render_trend(f, stack[2], app);
}

fn render_chart(f: &mut Frame, area: Rect, app: &App, name: &str, focused: bool) {
    let total: i64 = app.buckets.iter().map(|b| b.1).sum();
    let inner = panel(
        f,
        area,
        panel_title(name, Some(format!(" {}", fmt_dur(total)))),
        if focused { ACCENT } else { MUTED },
    );
    if inner.width < 18 || inner.height < 6 || app.buckets.is_empty() {
        return;
    }
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(1)])
        .split(inner);
    let chart_parts = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(5), Constraint::Min(10)])
        .split(sections[0]);

    // Scale: at least 10h (mono's axis), more if the busiest bucket exceeds it.
    let max_bucket = app.buckets.iter().map(|b| b.1).max().unwrap_or(0);
    let scale = (10 * 3600).max(max_bucket);
    draw_plot(f.buffer_mut(), chart_parts[0], chart_parts[1], app, scale);
    draw_labels(f.buffer_mut(), sections[1], app);
}

fn draw_plot(buf: &mut Buffer, y_area: Rect, plot: Rect, app: &App, scale: i64) {
    if plot.height <= 1 {
        return;
    }
    let body_h = plot.height.saturating_sub(1);
    let axis_y = plot.bottom().saturating_sub(1);
    let today_idx = today_bucket(app);

    // 5 gridlines: 0, scale/4 ... scale (labels in whole hours, like mono).
    for i in 0..=4u32 {
        let secs = scale * i as i64 / 4;
        let y = if i == 0 {
            axis_y
        } else {
            let rows = ((secs as f64 / scale as f64) * body_h as f64).ceil() as u16;
            axis_y.saturating_sub(rows.min(body_h))
        };
        let label = format!("{}h", secs / 3600);
        let lx = y_area.right().saturating_sub(label.len() as u16);
        buf.set_string(lx, y, label, Style::default().fg(MUTED));
        let sym = if i == 0 { "─" } else { "┄" };
        for x in plot.left()..plot.right() {
            buf[(x, y)]
                .set_symbol(sym)
                .set_style(Style::default().fg(SURFACE));
        }
    }

    let n = app.buckets.len() as u16;
    if n == 0 {
        return;
    }
    let slot_w = (plot.width / n).max(1);
    // Center the bars when plot is wider than n slots (few buckets, wide terminal).
    let used = slot_w * n;
    let start_x = plot.x + plot.width.saturating_sub(used) / 2;
    let bar_w = slot_w.saturating_sub(1).max(1);
    for (i, (_, secs)) in app.buckets.iter().enumerate() {
        if *secs <= 0 {
            continue;
        }
        let filled =
            (((*secs as f64 / scale as f64) * body_h as f64).ceil() as u16).clamp(1, body_h);
        let style = Style::default().fg(if Some(i) == today_idx {
            ACCENT
        } else if today_idx.is_none() {
            PRIMARY
        } else {
            MUTED
        });
        let x0 = start_x + i as u16 * slot_w;
        for y in axis_y.saturating_sub(filled)..axis_y {
            for x in x0..(x0 + bar_w).min(plot.right()) {
                buf[(x, y)].set_symbol("█").set_style(style);
            }
        }
    }
}

fn draw_labels(buf: &mut Buffer, area: Rect, app: &App) {
    if area.height == 0 || app.buckets.is_empty() {
        return;
    }
    let n = app.buckets.len() as u16;
    let slot_w = (area.width / n).max(1);
    let used = slot_w * n;
    let start_x = area.x + area.width.saturating_sub(used) / 2;
    let today_idx = today_bucket(app);
    for (i, (label, _)) in app.buckets.iter().enumerate() {
        // Skip labels that can't fit (e.g. 30 month days on a narrow terminal).
        let text = if slot_w >= 3 {
            label.as_str()
        } else {
            &label[..1.min(label.len())]
        };
        let lx = start_x + i as u16 * slot_w + slot_w.saturating_sub(text.len() as u16) / 2;
        let style = Style::default().fg(if Some(i) == today_idx { ACCENT } else { MUTED });
        buf.set_stringn(
            lx,
            area.y,
            text,
            area.right().saturating_sub(lx) as usize,
            style,
        );
    }
}

fn render_apps(f: &mut Frame, area: Rect, app: &App) {
    let s = &app.summary;
    let inner = panel(
        f,
        area,
        panel_title("Applications", Some(format!(" {}", fmt_dur(s.total_secs)))),
        MUTED,
    );
    if inner.width < 18 || inner.height < 2 {
        return;
    }
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(inner);
    // Header: App | Usage | Time (muted, right-aligned time)
    let parts = app_row_parts(sections[0]);
    let buf = f.buffer_mut();
    buf.set_string(parts[0].x, sections[0].y, "App", Style::default().fg(MUTED));
    buf.set_string(
        parts[1].x,
        sections[0].y,
        "Usage",
        Style::default().fg(MUTED),
    );
    buf.set_string(
        parts[2].right().saturating_sub(4),
        sections[0].y,
        "Time",
        Style::default().fg(MUTED),
    );

    if s.top_apps.is_empty() {
        let buf = f.buffer_mut();
        buf.set_string(
            sections[1].x,
            sections[1].y,
            "No apps recorded for this period.",
            Style::default().fg(MUTED),
        );
        return;
    }
    let max_value = s
        .top_apps
        .iter()
        .map(|a| a.seconds)
        .max()
        .unwrap_or(1)
        .max(1);
    let rows = sections[1].height as usize;
    for (i, a) in s.top_apps.iter().take(rows).enumerate() {
        let row = Rect::new(
            sections[1].x,
            sections[1].y + i as u16,
            sections[1].width,
            1,
        );
        render_app_row(f.buffer_mut(), row, a, max_value, i == 0, i == 0);
    }
}

fn app_row_parts(area: Rect) -> [Rect; 3] {
    let value_w = 8u16;
    let name_w = 14u16.min(area.width.saturating_sub(value_w + 1).max(6));
    let parts = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(name_w),
            Constraint::Min(0),
            Constraint::Length(value_w),
        ])
        .split(area);
    [parts[0], parts[1], parts[2]]
}

fn render_app_row(
    buf: &mut Buffer,
    area: Rect,
    a: &crate::analytics::AppUsage,
    max: i64,
    is_top: bool,
    selected: bool,
) {
    if selected {
        buf.set_style(area, Style::default().bg(SURFACE));
    }
    let parts = app_row_parts(area);
    let color = app_color(&a.exe_name);
    let name_style = if selected || is_top {
        Style::default().fg(color).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color)
    };
    let _ = a.category; // category column dropped in mono layout; shown via /skills-era table no longer
    let label = app_label(&a.exe_name, &a.exe_path);
    buf.set_stringn(
        parts[0].x,
        area.y,
        truncate(&label, parts[0].width as usize),
        parts[0].width as usize,
        name_style,
    );
    let bar_w = parts[1].width as usize;
    let filled = (((a.seconds as f64 / max as f64) * bar_w as f64).round() as usize).min(bar_w);
    let bar_style = Style::default().fg(if selected { ACCENT } else { color });
    let bg_style = Style::default().fg(SURFACE);
    for off in 0..bar_w {
        let (sym, st) = if off < filled { ("█", bar_style) } else { ("░", bg_style) };
        buf[(parts[1].x + off as u16, area.y)]
            .set_symbol(sym)
            .set_style(st);
    }
    let value = fmt_dur(a.seconds);
    let vx = parts[2].right().saturating_sub(value.len() as u16);
    let vstyle = if selected {
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color)
    };
    buf.set_stringn(vx, area.y, value, parts[2].width as usize, vstyle);
}

fn stat_line(label: &str, value: String) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{label:<11}"), Style::default().fg(MUTED)),
        Span::styled(value, Style::default().fg(TEXT)),
    ])
}

fn render_stats(f: &mut Frame, area: Rect, app: &App) {
    let s = &app.summary;
    let inner = panel(f, area, panel_title("Stats", None), MUTED);
    if inner.height < 3 {
        return;
    }
    let peak = s
        .by_hour
        .iter()
        .enumerate()
        .max_by_key(|(_, v)| *v)
        .map(|(h, _)| {
            let h12 = if h % 12 == 0 { 12 } else { h % 12 };
            format!("{h12} {}", if h < 12 { "AM" } else { "PM" })
        })
        .unwrap_or_else(|| "None".into());
    let lines = vec![
        stat_line("Apps used:", s.distinct_apps.to_string()),
        stat_line("Peak hour:", peak),
        stat_line("Focus time:", fmt_dur(s.longest_secs)),
    ];
    f.render_widget(Paragraph::new(lines), inner);
}

fn render_trend(f: &mut Frame, area: Rect, app: &App) {
    let label = app
        .summary
        .top_apps
        .first()
        .map(|a| truncate(&display_name(&a.exe_name), 16))
        .unwrap_or_else(|| "apps".into());
    let inner = panel(
        f,
        area,
        panel_title("Trend", Some(format!(" {label}"))),
        MUTED,
    );
    let data = &app.trend_buckets;
    if inner.width < 10 || inner.height < 3 || data.is_empty() {
        return;
    }
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(2), Constraint::Length(1)])
        .split(inner);
    let today_idx = today_bucket(app);
    let max = data.iter().map(|b| b.1 as u64).max().unwrap_or(1).max(1);
    let mut bars: Vec<SparklineBar> = Vec::new();
    let slot_w = (sections[0].width as usize / data.len()).max(1);
    for (i, (_, secs)) in data.iter().enumerate() {
        let style = Style::default().fg(if Some(i) == today_idx {
            ACCENT
        } else if today_idx.is_none() {
            PRIMARY
        } else {
            MUTED
        });
        for _ in 0..slot_w {
            bars.push(SparklineBar::from(*secs as u64).style(Some(style)));
        }
    }
    f.render_widget(Sparkline::default().data(bars).max(max), sections[0]);
    // labels follow the trend bucket labels (same as chart for now)
    let n = data.len() as u16;
    if n == 0 { return; }
    let slot_w = (sections[1].width / n).max(1);
    let used = slot_w * n;
    let start_x = sections[1].x + sections[1].width.saturating_sub(used) / 2;
    for (i, (label, _)) in data.iter().enumerate() {
        let text = if slot_w >= 3 { label.as_str() } else { &label[..1.min(label.len())] };
        let lx = start_x + i as u16 * slot_w + slot_w.saturating_sub(text.len() as u16) / 2;
        let style = Style::default().fg(if Some(i) == today_idx { ACCENT } else { MUTED });
        f.buffer_mut().set_stringn(lx, sections[1].y, text, sections[1].right().saturating_sub(lx) as usize, style);
    }
}

fn render_now(f: &mut Frame, area: Rect, app: &App) {
    let inner = panel(f, area, panel_title("Now", None), MUTED);
    if inner.width < 10 || inner.height == 0 {
        return;
    }
    let blink = app.ticks % 20 < 10;
    let has = !app.foreground_exe.is_empty();
    let ind = if blink && has { "●" } else { "○" };
    let friendly = display_name(&app.foreground_exe);
    let app_name = if has { friendly.as_str() } else { "Idle" };
    let elapsed = app
        .foreground_since
        .map(|t| t.elapsed().as_secs())
        .unwrap_or(0);
    let timer = format!(
        "{:02}:{:02}:{:02}",
        elapsed / 3600,
        (elapsed % 3600) / 60,
        elapsed % 60
    );
    let color = if has { ACTIVE } else { MUTED };

    let lines = if inner.height >= 2 {
        vec![
            Line::from(vec![
                Span::styled(ind, Style::default().fg(color)),
                Span::raw(" "),
                Span::styled(
                    truncate(app_name, inner.width.saturating_sub(2) as usize),
                    Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::styled("elapsed ", Style::default().fg(MUTED)),
                Span::styled(timer, Style::default().fg(color)),
            ]),
        ]
    } else {
        vec![Line::from(vec![
            Span::styled(ind, Style::default().fg(color)),
            Span::raw(" "),
            Span::styled(truncate(app_name, 18), Style::default().fg(TEXT)),
        ])]
    };
    f.render_widget(Paragraph::new(lines), inner);
}

fn render_footer(f: &mut Frame, area: Rect, app: &App) {
    let (text, style) = if app.input_active {
        (
            format!("/{}", app.input),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )
    } else if !app.message.is_empty() {
        (app.message.clone(), Style::default().fg(ACCENT))
    } else {
        (
            "Tab/1/2/3 view  / command  h/l period  g today  r refresh  q quit".into(),
            Style::default().fg(MUTED),
        )
    };
    f.render_widget(Paragraph::new(text).style(style), area);
}

fn draw_skills(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(6)])
        .split(area);
    let rows = app.skills.loaded.iter().map(|s| {
        Row::new(vec![
            Cell::from(Span::styled(
                s.name.clone(),
                Style::default()
                    .fg(app_color(&s.name))
                    .add_modifier(Modifier::BOLD),
            )),
            Cell::from(Span::styled(
                s.description.clone(),
                Style::default().fg(TEXT),
            )),
            Cell::from(Span::styled(
                s.root.to_string_lossy().into_owned(),
                Style::default().fg(MUTED),
            )),
        ])
    });
    let table = Table::new(
        rows,
        [
            Constraint::Percentage(25),
            Constraint::Percentage(50),
            Constraint::Percentage(25),
        ],
    )
    .header(
        Row::new(vec!["Skill (loaded)", "Description", "Source root"])
            .style(Style::default().fg(MUTED).add_modifier(Modifier::BOLD)),
    )
    .block(
        Block::default()
            .title(panel_title(
                "OpenCode Skills",
                Some(format!(" {} loaded", app.skills.loaded.len())),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(ACCENT)),
    );
    f.render_widget(table, chunks[0]);

    let broken = if app.skills.broken.is_empty() {
        "Broken skill dirs (no SKILL.md): none".to_string()
    } else {
        let list: Vec<String> = app
            .skills
            .broken
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        format!(
            "Broken skill dirs (no SKILL.md) - not loaded:\n{}",
            list.join("\n")
        )
    };
    let inner = panel(f, chunks[1], panel_title("Broken", None), MUTED);
    f.render_widget(
        Paragraph::new(broken)
            .style(Style::default().fg(MUTED))
            .wrap(Wrap { trim: true }),
        inner,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    fn sample_app(view: View) -> App {
        let mut summary = Summary::default();
        summary.total_secs = 2 * 3600;
        summary.distinct_apps = 3;
        summary.longest_secs = 1800;
        summary.by_hour[14] = 3600;
        summary.top_apps = vec![
            crate::analytics::AppUsage {
                exe_name: "chrome.exe".into(),
                exe_path: "C:\\Users\\devha\\AppData\\Local\\imput\\Helium\\Application\\chrome.exe".into(),
                category: "browser".into(),
                seconds: 3600,
            },
            crate::analytics::AppUsage {
                exe_name: "opencode-with-a-very-long-name.exe".into(),
                exe_path: "C:\\opencode.exe".into(),
                category: "dev".into(),
                seconds: 1800,
            },
        ];
        App {
            view,
            kind: RangeKind::Week,
            ref_date: NaiveDate::from_ymd_opt(2026, 12, 14).unwrap(),
            input: String::new(),
            input_active: false,
            show_help: false,
            summary,
            buckets: (0..7).map(|i| (format!("d{i}"), i * 900)).collect(),
            trend_buckets: (0..7).map(|i| (format!("d{i}"), (7-i) * 300)).collect(),
            skills: SkillsReport::default(),
            foreground: String::new(),
            foreground_exe: "chrome.exe".into(),
            foreground_since: Some(Instant::now()),
            ticks: 0,
            message: String::new(),
        }
    }

    #[test]
    fn renders_at_multiple_sizes_without_panicking() {
        for (w, h) in [(72, 18), (100, 28), (173, 46)] {
            for view in [View::Dashboard, View::Analytics, View::Skills] {
                let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
                let app = sample_app(view);
                term.draw(|f| draw(f, &app)).unwrap();
            }
        }
    }
}
