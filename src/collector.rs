use chrono::{DateTime, Local};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;
use windows::core::PWSTR;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};

#[derive(Debug, Clone)]
pub struct Sample {
    pub exe_path: String,
    pub exe_name: String,
    pub title: String,
    pub idle_secs: u64,
    pub ts: DateTime<Local>,
}

/// Display name for an exe: strip `.exe`, map well-known processes to friendly names.
/// `chrome.exe` -> `Chrome`, `windowsterminal.exe` -> `Windows Terminal`, `opencode.exe` -> `OpenCode`.
pub fn display_name(exe_name: &str) -> String {
    let stem = exe_name
        .strip_suffix(".exe")
        .or_else(|| exe_name.strip_suffix(".EXE"))
        .unwrap_or(exe_name)
        .to_lowercase();
    let friendly = match stem.as_str() {
        "chrome" => "Chrome",
        "msedge" => "Edge",
        "firefox" => "Firefox",
        "code" => "VS Code",
        "devenv" => "Visual Studio",
        "windowsterminal" | "wt" | "openconsole" => "Windows Terminal",
        "pwsh" | "powershell" => "PowerShell",
        "windowspowershell" => "PowerShell",
        "cmd" => "Command Prompt",
        "conhost" => "Console",
        "opencode" => "OpenCode",
        "t3 code (beta)" | "t3 code" => "T3 Code",
        "cargo" => "Cargo (Rust)",
        "rustc" => "Rust Compiler",
        "git" => "Git",
        "node" => "Node.js",
        "python" | "python3" => "Python",
        "discord" => "Discord",
        "slack" => "Slack",
        "spotify" => "Spotify",
        "explorer" => "Explorer",
        "whatsapp" => "WhatsApp",
        "zoom" => "Zoom",
        "teams" | "ms-teams" => "Teams",
        "notion" => "Notion",
        "obsidian" => "Obsidian",
        "figma" => "Figma",
        "codex" => "Codex",
        "claude" => "Claude",
        _ => {
            return if exe_name.to_lowercase().ends_with(".exe") {
                exe_name[..exe_name.len() - 4].to_string()
            } else {
                exe_name.to_string()
            }
        }
    };
    friendly.to_string()
}

const SHELLS: &[&str] = &[
    "pwsh.exe",
    "powershell.exe",
    "cmd.exe",
    "bash.exe",
    "zsh.exe",
    "fish.exe",
    "nu.exe",
    "windowsterminal.exe",
    "wt.exe",
    "openconsole.exe",
    "conhost.exe",
    "alacritty.exe",
    "wezterm.exe",
    "kitty.exe",
];
const HELPERS: &[&str] = &[
    "conhost.exe",
    "openconsole.exe",
    "fontdrvhost.exe",
    "dwm.exe",
];

fn is_shell(exe: &str) -> bool {
    SHELLS.contains(&exe.to_lowercase().as_str())
}

/// Hosts/containers are never counted as apps: a terminal at its prompt, the
/// shell desktop, or Analy itself. Only the software inside them counts
/// (T3 Code, OpenCode in a terminal, Chrome, ...), so a sample resolving to
/// one of these is dropped instead of recorded.
const HOSTS: &[&str] = &[
    "explorer.exe",
    "analy.exe",
    "win-analytics.exe",
];

fn is_host(exe: &str) -> bool {
    let e = exe.to_lowercase();
    SHELLS.contains(&e.as_str()) || HELPERS.contains(&e.as_str()) || HOSTS.contains(&e.as_str())
}

#[derive(Debug, Clone)]
struct ProcInfo {
    pid: u32,
    ppid: u32,
    exe: String,
}

/// Spawn the polling thread; it owns all Win32 calls and nothing else.
pub fn spawn(poll_secs: u64) -> Receiver<Sample> {
    let (tx, rx) = channel();
    std::thread::spawn(move || loop {
        if let Some(s) = sample_now() {
            if tx.send(s).is_err() {
                break; // UI gone
            }
        }
        std::thread::sleep(Duration::from_secs(poll_secs.max(1)));
    });
    rx
}

pub fn exe_name_of(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

fn idle_secs() -> u64 {
    // shortcut: GetTickCount64 wraps after ~584M years; not a real-world concern.
    unsafe {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        let now_ms = GetTickCount64();
        if GetLastInputInfo(&mut info).as_bool() {
            return now_ms.saturating_sub(info.dwTime as u64) / 1000;
        }
        0
    }
}

fn exe_path_for_pid(pid: u32) -> Option<String> {
    unsafe {
        let handle: HANDLE =
            OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        res.ok()?;
        buf.truncate(len as usize);
        let path = String::from_utf16_lossy(&buf);
        if path.is_empty() {
            None
        } else {
            Some(path)
        }
    }
}

fn snapshot_processes() -> Vec<ProcInfo> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                out.push(ProcInfo {
                    pid: entry.th32ProcessID,
                    ppid: entry.th32ParentProcessID,
                    exe: String::from_utf16_lossy(&entry.szExeFile[..len]),
                });
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Process creation time as a comparable FILETIME u64 (0 if unavailable).
fn start_tick(pid: u32) -> u64 {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) else {
            return 0;
        };
        let mut creation = windows::Win32::Foundation::FILETIME::default();
        let mut exit = windows::Win32::Foundation::FILETIME::default();
        let mut kernel = windows::Win32::Foundation::FILETIME::default();
        let mut user = windows::Win32::Foundation::FILETIME::default();
        let r = GetProcessTimes(h, &mut creation, &mut exit, &mut kernel, &mut user);
        let _ = CloseHandle(h);
        if r.is_ok() {
            ((creation.dwHighDateTime as u64) << 32) | creation.dwLowDateTime as u64
        } else {
            0
        }
    }
}

/// The foreground window belongs to the terminal/shell process; the tool actually
/// being used (opencode, cargo, ...) is a descendant. Walk down the process tree:
/// through shells, then to the most recently started non-shell direct child.
/// shortcut: multiple concurrent terminal jobs -> latest-started child wins.
fn latest<'a>(list: &[&'a ProcInfo]) -> &'a ProcInfo {
    list.iter()
        .copied()
        .max_by_key(|p| start_tick(p.pid))
        .unwrap_or(list[0])
}

fn effective_pid(fg_pid: u32, procs: &[ProcInfo]) -> u32 {
    let mut cur = fg_pid;
    loop {
        let children: Vec<&ProcInfo> = procs
            .iter()
            .filter(|p| p.ppid == cur && !HELPERS.contains(&p.exe.to_lowercase().as_str()))
            .collect();
        if children.is_empty() {
            return cur;
        }
        let non_shell: Vec<&ProcInfo> = children
            .iter()
            .filter(|p| !is_shell(&p.exe))
            .copied()
            .collect();
        if !non_shell.is_empty() {
            return latest(&non_shell).pid;
        }
        cur = latest(&children).pid; // descend through the shell layer
    }
}

fn sample_now() -> Option<Sample> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        // Terminal/shell foreground -> resolve to the CLI tool running inside it.
        // Non-terminal apps (Chrome, VS Code...) have no non-shell children, so
        // effective_pid returns the foreground process itself in practice.
        let procs = snapshot_processes();
        let fg_exe = procs
            .iter()
            .find(|p| p.pid == pid)
            .map(|p| p.exe.clone())
            .unwrap_or_default();
        let eff_pid = if is_shell(&fg_exe) {
            effective_pid(pid, &procs)
        } else {
            pid
        };
        let exe_path = exe_path_for_pid(eff_pid).or_else(|| exe_path_for_pid(pid))?;
        if exe_path.is_empty() {
            return None;
        }
        if is_host(&exe_name_of(&exe_path)) {
            // Session boundary, not an app: empty exe_name tells the store to
            // close the current session without recording host time.
            return Some(Sample {
                exe_path: String::new(),
                exe_name: String::new(),
                title: String::new(),
                idle_secs: idle_secs(),
                ts: Local::now(),
            });
        }

        let mut tbuf = vec![0u16; 512];
        let tlen = GetWindowTextW(hwnd, &mut tbuf);
        let title = if tlen > 0 {
            String::from_utf16_lossy(&tbuf[..tlen as usize])
        } else {
            String::new()
        };

        Some(Sample {
            exe_name: exe_name_of(&exe_path),
            exe_path,
            title,
            idle_secs: idle_secs(),
            ts: Local::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_strip_exe_and_friendlify_known_apps() {
        assert_eq!(display_name("chrome.exe"), "Chrome");
        assert_eq!(display_name("windowsterminal.exe"), "Windows Terminal");
        assert_eq!(display_name("pwsh.exe"), "PowerShell");
        assert_eq!(display_name("opencode.exe"), "OpenCode");
        assert_eq!(display_name("T3 Code (Beta).exe"), "T3 Code");
        assert_eq!(display_name("code.exe"), "VS Code");
        assert_eq!(display_name("someapp.exe"), "someapp");
        assert_eq!(display_name("SomeApp.EXE"), "SomeApp");
    }

    #[test]
    fn hosts_are_never_counted_but_software_is() {
        for host in ["WindowsTerminal.exe", "pwsh.exe", "conhost.exe", "explorer.exe", "analy.exe"] {
            assert!(is_host(host), "{host} should be a host");
        }
        for app in ["T3 Code (Beta).exe", "opencode.exe", "chrome.exe", "Code.exe"] {
            assert!(!is_host(app), "{app} is real software");
        }
    }

    #[test]
    fn effective_pid_descends_through_shells_to_cli_tool() {
        // WindowsTerminal(100) -> pwsh(200) -> opencode(300); pwsh also has cargo(301, older)
        let procs = vec![
            ProcInfo {
                pid: 100,
                ppid: 1,
                exe: "windowsterminal.exe".into(),
            },
            ProcInfo {
                pid: 200,
                ppid: 100,
                exe: "pwsh.exe".into(),
            },
            ProcInfo {
                pid: 300,
                ppid: 200,
                exe: "opencode.exe".into(),
            },
            ProcInfo {
                pid: 301,
                ppid: 200,
                exe: "cargo.exe".into(),
            },
            ProcInfo {
                pid: 302,
                ppid: 200,
                exe: "conhost.exe".into(),
            },
        ];
        // start_tick is 0 for fake pids, so max picks an arbitrary non-shell child;
        // the invariant under test: not the terminal, not the shell, not the helper.
        let eff = effective_pid(100, &procs);
        assert!(eff == 300 || eff == 301, "got {eff}");
    }

    #[test]
    fn effective_pid_without_children_is_foreground_itself() {
        let procs = vec![ProcInfo {
            pid: 42,
            ppid: 1,
            exe: "chrome.exe".into(),
        }];
        assert_eq!(effective_pid(42, &procs), 42);
    }
}
