# win-analytics — Terminal Digital-Wellbeing Analytics (Windows, Rust)

> Ponytail/lite: smallest thing that fully works. One binary, polling, one SQLite file.
> No daemon/service, no web UI, no screenshots, no keylogging — foreground-app metadata only.

## 1. Goal

A Rust TUI that records how long each Windows app is in the foreground and answers,
for **day / week / month**:

- Total active time, % idle/locked, longest single session
- Which apps, how many distinct apps, top apps by time + share (%)
- How many **OpenCode skills are loaded** on this machine, listed by name — `/skills` view (§9)
- When you were active — hourly heatmap

## 2. Assumptions (change these before building, they reshape §7)

1. `/skills` = **OpenCode skills loaded on this machine**: count + list, read from
   the filesystem roots OpenCode itself discovers (§9). An external TUI cannot see
   a live session's in-memory skill list, so this mirrors OpenCode by scanning the
   same roots — plugin-injected skills with no files on disk are invisible (§13).
   Verified on this machine: loaded skills live in `~/.agents/skills` (3 dirs, each
   with `SKILL.md`); the 8 ECC dirs in `~/.config/opencode/skills` have **no**
   `SKILL.md` and are therefore *not* loaded — the scanner must report them as
   broken, not count them.
2. App categories (Dev, Browser, …) still exist, but only as a column in
   `/analytics` — they no longer drive the `/skills` view.
2. "Using" an app = it is the foreground window while the user is not idle.
3. Local-only, single user, single machine. No sync/account in v1.

## 3. Stack (each pick is the boring default)

| Need | Crate | Why / lazy alternative rejected |
|---|---|---|
| TUI | `ratatui` + `crossterm` | Standard Rust TUI; no web frontend |
| Windows APIs | `windows` (Win32 features) | Typed wrappers over user32/kernel32 |
| Storage | `rusqlite` (`bundled`) | One file, no DB server, ships its own C build |
| Time | `chrono` | `strftime` grouping in SQL matches its formats |
| Config | `serde` + `toml` | Plain editable file in `%APPDATA%` |
| Errors | `anyhow` | Binary app — no typed error tree needed |

Minimum platform: Windows 10/11 x64, stable Rust. One `cargo build --release` → one `.exe`.

## 4. Layout — single crate, 6 modules, no workspace

```
win-analytics/
├─ Cargo.toml
├─ ARCHITECTURE.md          # this file
└─ src/
   ├─ main.rs       # owns threads, wires channel, runs TUI loop
   ├─ collector.rs  # Windows sampling only (no SQL, no TUI in here)
   ├─ store.rs      # SQLite open/migrate, session writer, queries
   ├─ analytics.rs  # day/week/month aggregation → plain structs for UI
   ├─ skills.rs     # OpenCode skill-root scanner (count/list only, §9)
   ├─ ui.rs         # ratatui screens: Dashboard / Analytics / Skills
   └─ config.rs     # load/save %APPDATA%\win-analytics\config.toml
```

Rule: data flows one way — `collector → store → analytics → ui`.
UI never calls Win32; collector never touches SQL.

## 5. Data flow

```
Win32 poll (every 2s, collector thread)
  └─ Sample { exe_path, exe_name, title, ts, idle_secs }
       └─ mpsc channel
            └─ store thread (sole owner of the SQLite connection)
                 ├─ merges into open session or closes+opens one
                 └─ writes to DB (WAL mode)
UI thread (main)
  └─ every 2s tick AND on navigation: analytics::query(range) → render
```

Single-writer thread = no locks, no connection pool, no async runtime.
`tokio` is deliberately absent.

## 6. Windows collector (`collector.rs`)

Poll, don't hook. `SetWinEventHook` is more code, more edge cases, same result.

Per tick:
1. `GetForegroundWindow()` → HWND
2. `GetWindowThreadProcessId(hwnd, &mut pid)` → PID
3. `OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ)` +
   `QueryFullProcessImageNameW(pid)` → exe path; `exe_name` = file part
4. `GetWindowTextW(hwnd)` → title (stored, but see privacy §9)
5. `GetLastInputInfo` + `GetTickCount64` → idle seconds. `>60s` ⇒ idle sample.
   Also treat screen-lock as idle (idle timer covers it in practice).
6. Send sample; close process handle immediately (leaking handles is the classic bug here).

Errors per-tick (elevated/blocked processes) → skip that tick, keep last state. Never crash the loop.
Shortcut limit: 2s polling ⇒ sessions <2s can be missed/merged, `shortcut: raise precision only if sub-2s apps matter`.

## 7. Storage (`store.rs`) — `%APPDATA%\win-analytics\analytics.db`

```sql
CREATE TABLE IF NOT EXISTS apps (
  id          INTEGER PRIMARY KEY,
  exe_path    TEXT UNIQUE NOT NULL,   -- identity; same exe, different path = different row
  exe_name    TEXT NOT NULL,
  category    TEXT NOT NULL DEFAULT 'Uncategorized',
  first_seen  TEXT NOT NULL,          -- ISO8601 local time
  last_seen   TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
  id          INTEGER PRIMARY KEY,
  app_id      INTEGER NOT NULL REFERENCES apps(id),
  title       TEXT,                   -- nullable: privacy mode stores NULL (§9)
  started_at  TEXT NOT NULL,          -- ISO8601 local
  ended_at    TEXT NOT NULL,
  seconds     INTEGER NOT NULL
);
CREATE INDEX idx_sessions_time ON sessions(started_at);
```

Session merge rule (store thread): if sample's exe equals the open session's exe
and gap ≤ 10s, extend `ended_at`; else close it and open a new one. Idle samples
close the open session. On shutdown, close any open session at `now`.

No event-per-tick table in v1 — sessions are enough for every screen, and the DB stays small.

## 8. Analytics (`analytics.rs`) — one query fn, three ranges

```rust
enum Range { Day(Date), Week(Date), Month(u32, u32) }  // local time, current period by default
struct AppUsage  { exe_name, category, seconds, share_pct, sessions }
struct CategoryUsage{ category, app_count, seconds, share_pct }  // app categories, not OpenCode skills
struct Summary   { total_secs, idle_secs, distinct_apps, longest_secs,
                   top_apps: Vec<AppUsage>, by_category: Vec<CategoryUsage>,
                   by_hour: [u32; 24] }   // heatmap row for the period
fn query(db: &Connection, range: Range) -> anyhow::Result<Summary>
```

SQL shape (range adds a `WHERE started_at >= ? AND < ?`):
`SELECT ... SUM(seconds) ... GROUP BY app_id ORDER BY SUM(seconds) DESC`.
Share, counts, longest = computed in Rust from those rows — no clever SQL.
Week = Mon–Sun (`chrono::Weekday`), month = calendar month. Boundary correctness
is tested, not eyeballed (§11).

## 9. TUI + slash commands (`ui.rs`)

```
┌ win-analytics ─ Day: 2026-12-14 ───────── 09:41:12 ─┐
│ Active 5h 12m   Idle 1h 03m   Apps 14   Longest 1h40m │  header (all views)
├───────────────────────────────────────────────────────┤
│ View body: Dashboard | Analytics | Skills             │
│ /  ← command input when '/' pressed (footer)          │
└───────────────────────────────────────────────────────┘
```

| Input | Effect |
|---|---|
| `1` / `2` / `3` | Dashboard / Analytics / Skills |
| `/analytics day\|week\|month` | Analytics view over that range (default: month) |
| `/skills` | OpenCode skills loaded: count + table (name · description · source root), from §9 scanner; broken dirs (no `SKILL.md`) listed separately at the bottom |
| `/day`, `/week`, `/month` | Re-range current view |
| `/prev`, `/next` | Previous/next day/week/month period |
| `/help`, `/quit` (`q`) | Help overlay / exit (flushes open session) |

Analytics view = bar chart (top apps) + table (app, category, sessions, time, %) + 24h heatmap strip.
Dashboard = today only; top-5 + this-week mini bars. That is all — no settings screen in v1
(category edits go in `config.toml`, §10).

### `/skills` — OpenCode skills scanner (`skills.rs`)

```rust
struct SkillInfo { name: String, description: String, root: PathBuf, dir: PathBuf }
struct SkillsReport { loaded: Vec<SkillInfo>, broken: Vec<PathBuf> } // broken = dir without SKILL.md
fn scan(roots: &[PathBuf]) -> SkillsReport
```

- Default roots (OpenCode's well-known discovery paths, first wins on name clash):
  `~/.config/opencode/skills`, `~/.agents/skills`, `~/.claude/skills`,
  `./.opencode/skills` (project, if run inside one). Overridable via
  `[opencode] skill_roots` in `config.toml` — do **not** parse `opencode.json`;
  a second schema to track is exactly the bloat this app avoids.
- A skill counts as loaded iff `<root>/<dir>/SKILL.md` exists. Name/description =
  hand-parsed `name:` / `description:` frontmatter lines at the top of that file
  (no YAML crate). `shortcut: quoted/multiline YAML breaks this, fall back to dir name`.
- No DB table, no caching across runs: re-scan on entering `/skills` (and at startup
  for the header count). It is a few dozen small files — caching is premature.
- Header shows `Skills: N loaded` on every view, so the count is visible without opening `/skills`.

## 10. Config, privacy, security

`config.toml` (created with defaults on first run):
```toml
poll_secs = 2
idle_after_secs = 60
store_titles = true          # false → title stored as NULL
[categories]                 # app grouping column in /analytics only (NOT /skills)
code = ["Code.exe", "devenv.exe"]
browser = ["chrome.exe", "firefox.exe", "msedge.exe"]
[opencode]
skill_roots = []             # empty = defaults in §9 scanner; add paths to extend
```

- Unknown exe → `Uncategorized` in `/analytics`, so you tag it in `config.toml`.
- Data never leaves the machine: no network code at all in v1.
- **Never log keystrokes, screenshots, or clipboard** — foreground metadata only.
- DB + config under `%APPDATA%`; `.exe` needs no admin rights (elevated apps' paths may be skipped).

## 11. Build order + thread plan (parallel: 2 workstreams)

**A. Collector + store** (no UI): scaffold crate → `collector` thread → `store` sessions
on a real DB. Doctorable alone: run 2 minutes, quit, inspect DB with any SQLite viewer.
**B. Analytics + TUI + skills scanner** (can start against a seeded fake DB): `analytics::query` →
three views → slash commands, plus `skills::scan` over the §9 roots. Seed script inserts known
sessions so `/analytics` numbers are checkable by hand; `/skills` is checkable against the real
`~/.agents/skills` on this machine today.

Milestone 1 (MVP): A+B happy path — run it a day, numbers match Task Manager-ish sanity.
Milestone 2: `/prev`/`/next`, heatmap polish, category defaults for common exes.
Deferred (named, not built): CSV export, idle-chart view, autostart/tray, sync.

## 12. Tests (small, assert-based, no framework ceremony)

- Session merge: same exe → extended; exe switch → closed; idle → closed.
- Range boundaries: session at Mon 00:00 belongs to that week; Dec 31 ≠ Jan.
- Share math: top-app % sums ≤ 100; idle excluded from app totals.
- Collector: unit-test the pure parts (exe_name extraction, idle calc); Win32 calls manual-only.
- Skills scanner: fixture roots with (a) valid `SKILL.md` frontmatter, (b) dir without
  `SKILL.md` → appears in `broken`, not counted, (c) duplicate name across roots → first root wins.

## 13. Risks

- Laptops sleep/lock mid-session → gap-close rule (§7) absorbs it; expect small overcount on crash (unclean exit leaves last session open-ended by ≤ poll+merge window).
- Polling misses rapid app-switching (<2s) — accepted, §6 shortcut.
- Two config files exist on this machine already (ECC leftovers) — this app uses only its own `%APPDATA%\win-analytics\`, nothing shared.
- `/skills` mirrors OpenCode by filesystem scan, not by asking a live session: skills a plugin
  injects in-memory with no `SKILL.md` on disk won't appear, and a skill installed mid-day shows
  only on next scan (re-scan on entering the view bounds this). The 8 ECC dirs currently in
  `~/.config/opencode/skills` will correctly show as broken until someone adds their `SKILL.md` files.
