use ratatui::style::Color;

#[derive(Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub background: Color,
    pub grid: Color,
    pub blue: Color,
    pub primary: Color,
    pub accent: Color,
    pub muted: Color,
    pub text: Color,
    pub bright: Color,
    pub pink: Color,
    pub green: Color,
    pub band: Color,
}

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

// Terminal colors adapted to Analy's UI roles. The first entry is the default.
pub static THEMES: &[Theme] = &[
    Theme {
        name: "tokyonight",
        background: rgb(0x1a1b26),
        grid: rgb(0x3b4261),
        blue: rgb(0x7aa2f7),
        primary: rgb(0x7dcfff),
        accent: rgb(0xe0af68),
        muted: rgb(0x565f89),
        text: rgb(0xa9b1d6),
        bright: rgb(0xc0caf5),
        pink: rgb(0xf7768e),
        green: rgb(0x9ece6a),
        band: rgb(0x289ddd),
    },
    Theme {
        name: "dracula",
        background: rgb(0x282a36),
        grid: rgb(0x44475a),
        blue: rgb(0xbd93f9),
        primary: rgb(0x8be9fd),
        accent: rgb(0xf1fa8c),
        muted: rgb(0x8996c4),
        text: rgb(0xf8f8f2),
        bright: rgb(0xffffff),
        pink: rgb(0xff79c6),
        green: rgb(0x50fa7b),
        band: rgb(0x53bcd4),
    },
    Theme {
        name: "mocha",
        background: rgb(0x1e1e2e),
        grid: rgb(0x45475a),
        blue: rgb(0x89b4fa),
        primary: rgb(0x94e2d5),
        accent: rgb(0xf9e2af),
        muted: rgb(0x9399b2),
        text: rgb(0xcdd6f4),
        bright: rgb(0xf5e0dc),
        pink: rgb(0xf38ba8),
        green: rgb(0xa6e3a1),
        band: rgb(0x74c7ec),
    },
    Theme {
        name: "nord",
        background: rgb(0x2e3440),
        grid: rgb(0x4c566a),
        blue: rgb(0x81a1c1),
        primary: rgb(0x88c0d0),
        accent: rgb(0xebcb8b),
        muted: rgb(0x93a1b9),
        text: rgb(0xd8dee9),
        bright: rgb(0xeceff4),
        pink: rgb(0xd08770),
        green: rgb(0xa3be8c),
        band: rgb(0x5e81ac),
    },
    Theme {
        name: "gruvbox",
        background: rgb(0x282828),
        grid: rgb(0x504945),
        blue: rgb(0x83a598),
        primary: rgb(0x8ec07c),
        accent: rgb(0xfabd2f),
        muted: rgb(0xa89984),
        text: rgb(0xebdbb2),
        bright: rgb(0xfbf1c7),
        pink: rgb(0xfb4934),
        green: rgb(0xb8bb26),
        band: rgb(0x689d6a),
    },
    Theme {
        name: "solarized",
        background: rgb(0x002b36),
        grid: rgb(0x164956),
        blue: rgb(0x268bd2),
        primary: rgb(0x2aa198),
        accent: rgb(0xb58900),
        muted: rgb(0x839496),
        text: rgb(0x93a1a1),
        bright: rgb(0xfdf6e3),
        pink: rgb(0xd33682),
        green: rgb(0x859900),
        band: rgb(0x268bd2),
    },
];

pub fn find(name: &str) -> Option<&'static Theme> {
    THEMES
        .iter()
        .find(|theme| theme.name.eq_ignore_ascii_case(name))
}

impl Theme {
    pub fn next(&self) -> &'static Theme {
        let index = THEMES.iter().position(|t| t == self).unwrap_or(0);
        &THEMES[(index + 1) % THEMES.len()]
    }
}
