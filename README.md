# Analy

A Windows terminal app (TUI) that tracks how long each app is in the foreground,
and shows your day / week / month in app usage, hourly activity, and stats —
plus how many OpenCode skills are loaded on this machine.

![Analy dashboard](assets/screenshot.png)

## Features

- **Dashboard** — today's total time, apps used, skills loaded, hourly chart,
  per-app usage bars, stats (peak hour, focus time), a trend chart, and the
  app you're using right now
- **Analytics** — same picture over a day, week, or month
- **Skills** — scans OpenCode skill roots on this machine and lists loaded
  skills (a skill counts as loaded when its folder has a `SKILL.md`)
- **Hosts are not counted as apps** — a terminal at its prompt, `explorer.exe`,
  and Analy itself are skipped; only the software inside them is recorded
  (e.g. T3 Code or OpenCode running in Windows Terminal)
- **Wall clock** — live time in the summary header, at the bottom of the
  Peak hour pane, and in the footer at any terminal width
- Local only: one SQLite database, no account, no sync, no network.
  Foreground-app metadata only — no keystrokes, screenshots, or clipboard.

## Run

Requires Windows 10/11 and a stable Rust toolchain.

```powershell
cargo build --release
.\target\release\win-analytics.exe
```

Or run without building first:

```powershell
cargo run --release
```

Data (database + config) is stored in `%APPDATA%\win-analytics\`
(`analytics.db`, `config.toml`), created on first run. Set `WIN_ANALYTICS_HOME`
to keep it somewhere else.

## Keys

| Key | Action |
|---|---|
| `Tab` or `1` / `2` / `3` | Cycle views / Dashboard / Analytics / Skills |
| `d` / `w` / `m` | Today / week / month |
| `t` | Switch between total activity and the top app's trend |
| `b` | Toggle the dotted line and bar chart |
| `c` | Cycle through built-in color themes |
| `?` | Toggle help |
| `h` / `←`, `l` / `→` | Previous / next period |
| `g` | Jump back to today |
| `r` | Refresh (re-scans skills) |
| `/` | Command input — e.g. `/analytics week`, `/skills`, `/day`, `/prev`, `/next`, `/help`, `/quit` |
| `q` | Quit |

## Themes

Press `c` to switch themes in any view. The footer shows the active theme.
Enter `/theme` to list names or `/theme dracula` to choose one directly.
Analy saves your choice in its local database and restores it on startup.

Tokyo Night (`tokyonight`) is the default. The other palettes are Dracula
(`dracula`), Catppuccin Mocha (`mocha`), Nord (`nord`), Gruvbox Dark
(`gruvbox`), and Solarized Dark (`solarized`). The colors draw inspiration
from [Kitty's terminal themes](https://github.com/kovidgoyal/kitty-themes).

## Config

`%APPDATA%\win-analytics\config.toml` (created with defaults on first run):

```toml
poll_secs = 2          # how often the foreground app is sampled
idle_after_secs = 60   # idle longer than this doesn't count as app time
store_titles = true    # false to not store window titles

[categories]           # optional app grouping for analytics
code = ["Code.exe", "devenv.exe"]
browser = ["chrome.exe", "firefox.exe", "msedge.exe"]

[opencode]
skill_roots = []       # empty = default OpenCode skill roots
```

## How it works

One binary, polling every 2 seconds: the collector reads the foreground
window/process via Win32, a store thread merges samples into sessions in
SQLite, and the TUI renders day/week/month aggregates from it.
See [ARCHITECTURE.md](ARCHITECTURE.md) for the full design.
