mod analytics;
mod collector;
mod config;
mod skills;
mod store;
mod theme;
mod ui;

use analytics::{app_bucket_totals, bucket_totals, query, RangeKind};
use anyhow::Result;
use chrono::Local;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use std::io::{IsTerminal, Stdout};
use std::time::Duration;
use ui::{App, View};

const HELP: &str = "\
Analy (win-analytics) - Windows terminal app-usage tracker (TUI)

Usage: analy [--help|--version]

Run with no arguments in a terminal to open the dashboard.
Tracks how long each app is in the foreground (day/week/month),
plus OpenCode skills loaded on this machine. Local only, no network.

Keys: Tab/1/2/3 views, d/w/m range, h/l or arrows period,
      t trend, b bars, c theme, ? help, / commands, q quit
Data: %APPDATA%\\win-analytics\\ (override with WIN_ANALYTICS_HOME)
";

fn main() -> Result<()> {
    // --help/--version and non-TTY (piped/redirected) must not enter the TUI:
    // crossterm/ratatui would garble output and wait forever for keys.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let known = |a: &String| matches!(a.as_str(), "-h" | "--help" | "-V" | "--version");
    if let Some(bad) = args.iter().find(|a| !known(a)) {
        eprint!("analy: unknown argument: {bad}\n\n{HELP}");
        std::process::exit(2);
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return Ok(());
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("analy {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        eprint!("analy: needs an interactive terminal (stdin/stdout is not a TTY).\nRun it in Windows Terminal / pwsh, or use `analy --help`.\n");
        std::process::exit(2);
    }

    let dir = config::Config::data_dir();
    let cfg = config::Config::load_or_create(&dir)?;
    let skill_roots: Vec<std::path::PathBuf> = if cfg.opencode.skill_roots.is_empty() {
        skills::default_roots()
    } else {
        cfg.opencode.skill_roots.clone()
    };

    let mut store = store::Store::open(&dir.join("analytics.db"))?;
    let rx = collector::spawn(cfg.poll_secs);

    let mut app = App {
        view: View::Dashboard,
        theme: store.load_theme()?,
        trend: false,
        bars: false,
        kind: RangeKind::Day,
        ref_date: Local::now().date_naive(),
        input: String::new(),
        input_active: false,
        show_help: false,
        summary: query(&store.conn, RangeKind::Day, Local::now().date_naive())?,
        buckets: bucket_totals(&store.conn, RangeKind::Day, Local::now().date_naive())?,
        trend_buckets: {
            let ref_date = Local::now().date_naive();
            let s = query(&store.conn, RangeKind::Day, ref_date)?;
            match s.top_apps.first() {
                Some(a) => app_bucket_totals(&store.conn, RangeKind::Day, ref_date, &a.exe_path)?,
                None => bucket_totals(&store.conn, RangeKind::Day, ref_date)?,
            }
        },
        skills: skills::scan(&skill_roots),
        foreground: String::new(),
        foreground_exe: String::new(),
        foreground_since: None,
        ticks: 0,
        message: String::new(),
    };

    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &mut app, &mut store, &cfg, &rx, &skill_roots);
    ratatui::restore();
    store.flush();
    result
}

fn refresh(app: &mut App, store: &store::Store) -> Result<()> {
    app.summary = query(&store.conn, app.kind, app.ref_date)?;
    app.buckets = bucket_totals(&store.conn, app.kind, app.ref_date)?;
    app.trend_buckets = match app.summary.top_apps.first() {
        Some(a) => app_bucket_totals(&store.conn, app.kind, app.ref_date, &a.exe_path)?,
        None => app.buckets.clone(),
    };
    Ok(())
}

fn run(
    terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<Stdout>>,
    app: &mut App,
    store: &mut store::Store,
    cfg: &config::Config,
    rx: &std::sync::mpsc::Receiver<collector::Sample>,
    skill_roots: &[std::path::PathBuf],
) -> Result<()> {
    let mut last_refresh = std::time::Instant::now();
    let mut last_sample = std::time::Instant::now();
    loop {
        // Drain collector samples into SQLite (main thread = sole DB writer).
        let mut changed = false;
        while let Ok(s) = rx.try_recv() {
            last_sample = std::time::Instant::now();
            if s.exe_name.is_empty() {
                // Host boundary (terminal prompt / desktop / Analy itself):
                // close the session, record nothing.
                app.foreground.clear();
                app.foreground_exe.clear();
                app.foreground_since = None;
                store.close_session();
                changed = true;
                continue;
            }
            app.foreground = format!("{} -- {}", s.exe_name, s.title);
            if s.exe_name != app.foreground_exe {
                app.foreground_exe = s.exe_name.clone();
                app.foreground_since = Some(std::time::Instant::now());
            }
            store.ingest(&s, cfg)?;
            changed = true;
        }
        if changed || last_refresh.elapsed() >= Duration::from_secs(cfg.poll_secs.max(1)) {
            refresh(app, store)?;
            last_refresh = std::time::Instant::now();
        }

        // Hosts (terminal prompt, Analy's own window) send no samples, so a
        // stale foreground would keep ticking up as "currently active".
        if last_sample.elapsed() > Duration::from_secs(cfg.poll_secs.max(1) * 3)
            && !app.foreground_exe.is_empty()
        {
            app.foreground_exe.clear();
            app.foreground_since = None;
        }

        app.ticks = app.ticks.wrapping_add(1);
        terminal.draw(|f| ui::draw(f, app))?;

        if !event::poll(Duration::from_millis(250))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        app.message.clear();

        if app.input_active {
            match key.code {
                KeyCode::Esc => {
                    app.input_active = false;
                    app.input.clear();
                }
                KeyCode::Enter => {
                    let cmd = app.input.trim().to_string();
                    app.input.clear();
                    app.input_active = false;
                    if exec_command(app, store, &cmd, skill_roots)? {
                        break; // /quit
                    }
                }
                KeyCode::Backspace => {
                    app.input.pop();
                }
                KeyCode::Char(c) => app.input.push(c),
                _ => {}
            }
            continue;
        }

        match key.code {
            KeyCode::Char('q') => break,
            KeyCode::Char('c') => select_theme(app, store, app.theme.next()),
            KeyCode::Char('?') => app.show_help = !app.show_help,
            KeyCode::Char('b') => app.bars = !app.bars,
            KeyCode::Char('t') => app.trend = !app.trend,
            KeyCode::Char('d') => set_kind(app, "day"),
            KeyCode::Char('w') => set_kind(app, "week"),
            KeyCode::Char('m') => set_kind(app, "month"),
            KeyCode::Tab => {
                app.view = match app.view {
                    View::Dashboard => View::Analytics,
                    View::Analytics => View::Skills,
                    View::Skills => View::Dashboard,
                };
                if app.view == View::Dashboard {
                    app.kind = RangeKind::Day;
                    app.ref_date = Local::now().date_naive();
                }
                if app.view == View::Skills {
                    app.skills = skills::scan(skill_roots);
                }
            }
            KeyCode::Char('1') => {
                app.view = View::Dashboard;
                app.kind = RangeKind::Day;
                app.ref_date = Local::now().date_naive();
            }
            KeyCode::Char('2') => app.view = View::Analytics,
            KeyCode::Char('3') => {
                app.view = View::Skills;
                app.skills = skills::scan(skill_roots);
            }
            KeyCode::Char('/') => app.input_active = true,
            KeyCode::Char('h') | KeyCode::Left => app.ref_date = app.kind.shift(app.ref_date, -1),
            KeyCode::Char('l') | KeyCode::Right => app.ref_date = app.kind.shift(app.ref_date, 1),
            KeyCode::Char('g') => app.ref_date = Local::now().date_naive(),
            KeyCode::Char('r') => app.skills = skills::scan(skill_roots),
            KeyCode::Esc => app.show_help = false,
            _ => {}
        }
        if matches!(
            key.code,
            KeyCode::Char('1')
                | KeyCode::Char('2')
                | KeyCode::Char('d' | 'w' | 'm')
                | KeyCode::Char('h')
                | KeyCode::Char('l')
                | KeyCode::Char('g')
                | KeyCode::Char('r')
                | KeyCode::Tab
                | KeyCode::Left
                | KeyCode::Right
        ) {
            refresh(app, store)?;
        }
    }
    Ok(())
}

fn select_theme(app: &mut App, store: &store::Store, theme: &'static theme::Theme) {
    app.theme = theme;
    if store.save_theme(theme).is_err() {
        app.message = format!(
            "{} applied for this session only. Could not save theme.",
            theme.name
        );
    }
}

/// Returns true when the app should quit.
fn exec_command(
    app: &mut App,
    store: &store::Store,
    cmd: &str,
    skill_roots: &[std::path::PathBuf],
) -> Result<bool> {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    match parts.first().copied().unwrap_or("") {
        "quit" | "q" => return Ok(true),
        "help" => app.show_help = !app.show_help,
        "theme" => {
            if let ["theme", name] = parts.as_slice() {
                if let Some(theme) = theme::find(name) {
                    select_theme(app, store, theme);
                    return Ok(false);
                }
            }
            let names = theme::THEMES
                .iter()
                .map(|t| t.name)
                .collect::<Vec<_>>()
                .join(", ");
            app.message = format!("Themes: {names}");
            return Ok(false);
        }
        "dashboard" => {
            app.view = View::Dashboard;
            app.kind = RangeKind::Day;
            app.ref_date = Local::now().date_naive();
        }
        "skills" => {
            app.view = View::Skills;
            app.skills = skills::scan(skill_roots);
        }
        "analytics" => {
            app.view = View::Analytics;
            if let Some(what) = parts.get(1) {
                set_kind(app, what);
            }
        }
        "day" => set_kind(app, "day"),
        "week" => set_kind(app, "week"),
        "month" => set_kind(app, "month"),
        "today" => app.ref_date = Local::now().date_naive(),
        "prev" => app.ref_date = app.kind.shift(app.ref_date, -1),
        "next" => app.ref_date = app.kind.shift(app.ref_date, 1),
        other => app.message = format!("unknown command: /{other} (try /help)"),
    }
    refresh(app, store)?;
    Ok(false)
}

fn set_kind(app: &mut App, what: &str) {
    app.kind = match what {
        "week" => RangeKind::Week,
        "month" => RangeKind::Month,
        _ => RangeKind::Day,
    };
    if app.kind == RangeKind::Day {
        app.ref_date = Local::now().date_naive(); // Day always means today
    }
}

