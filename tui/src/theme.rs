use ratatui::style::Color;
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Default,
    Graphite,
    Yaru,
    Discord,
    Spotify,
    Crimson,
    Midnight,
    Evergreen,
    Ember,
    Paper,
    Porcelain,
    Sandstone,
    Matcha,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dark,
    Light,
}

impl Mode {
    pub fn other(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn themes(self) -> &'static [Theme] {
        use Theme::*;
        match self {
            Self::Dark => &[
                Default, Graphite, Yaru, Discord, Spotify, Crimson, Midnight, Evergreen, Ember,
            ],
            Self::Light => &[Paper, Porcelain, Sandstone, Matcha],
        }
    }
}

impl Theme {
    fn all() -> impl Iterator<Item = Self> {
        Mode::Dark
            .themes()
            .iter()
            .chain(Mode::Light.themes())
            .copied()
    }

    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::all().find(|theme| theme.name().eq_ignore_ascii_case(name))
    }

    pub fn names() -> String {
        Self::all().map(Self::name).collect::<Vec<_>>().join(", ")
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Graphite => "Graphite",
            Self::Yaru => "Yaru",
            Self::Discord => "Discord",
            Self::Spotify => "Spotify",
            Self::Crimson => "Crimson",
            Self::Midnight => "Midnight",
            Self::Evergreen => "Evergreen",
            Self::Ember => "Ember",
            Self::Paper => "Paper",
            Self::Porcelain => "Porcelain",
            Self::Sandstone => "Sandstone",
            Self::Matcha => "Matcha",
        }
    }

    pub fn mode(self) -> Mode {
        if Mode::Light.themes().contains(&self) {
            Mode::Light
        } else {
            Mode::Dark
        }
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            Self::Default => &DEFAULT,
            Self::Graphite => &GRAPHITE,
            Self::Yaru => &YARU,
            Self::Discord => &DISCORD,
            Self::Spotify => &SPOTIFY,
            Self::Crimson => &CRIMSON,
            Self::Midnight => &MIDNIGHT,
            Self::Evergreen => &EVERGREEN,
            Self::Ember => &EMBER,
            Self::Paper => &PAPER,
            Self::Porcelain => &PORCELAIN,
            Self::Sandstone => &SANDSTONE,
            Self::Matcha => &MATCHA,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Appearance {
    active: Theme,
    inactive: Theme,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            active: Theme::Default,
            inactive: Theme::Paper,
        }
    }
}

impl Appearance {
    pub fn theme(self, mode: Mode) -> Theme {
        if self.active.mode() == mode {
            self.active
        } else {
            self.inactive
        }
    }

    pub fn active(self) -> Theme {
        self.active
    }

    pub fn select(self, active: Theme) -> Self {
        Self {
            active,
            inactive: self.theme(active.mode().other()),
        }
    }

    pub fn load() -> Self {
        preference_path()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|value| Self::parse(&value))
            .unwrap_or_default()
    }

    fn parse(value: &str) -> Self {
        // A legacy preference contains only the active theme.
        let mut lines = value.trim().lines();
        let Some(active) = lines.next().and_then(Theme::parse) else {
            return Self::default();
        };
        let mut preferences = Self::default().select(active);
        let inactive = lines
            .next()
            .and_then(Theme::parse)
            .filter(|theme| theme.mode() != active.mode());
        if let Some(theme) = inactive {
            preferences.inactive = theme;
        }
        preferences
    }

    pub fn save(self) -> io::Result<()> {
        let path = preference_path()
            .ok_or_else(|| io::Error::other("Could not locate your config directory"))?;
        let directory = path.parent().expect("theme file has a parent directory");
        fs::create_dir_all(directory)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let temporary = directory.join(format!(
            ".theme.{}.{}",
            std::process::id(),
            stamp.as_nanos()
        ));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = writeln!(file, "{}\n{}", self.active.name(), self.inactive.name(),)
            .and_then(|()| fs::rename(&temporary, path));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

fn preference_path() -> Option<PathBuf> {
    let directory = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".config"))
        })?;
    Some(directory.join("solidtime-tui/theme"))
}

pub struct Palette {
    pub background: Color,
    pub surface: Color,
    pub alternate_row: Color,
    pub highlight: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub green: Color,
    pub red: Color,
    pub amber: Color,
    pub chart_track: Color,
    pub graph: [Color; 5],
    pub pulse: [Color; 5],
}

const DEFAULT: Palette = Palette {
    background: Color::Rgb(15, 15, 20),
    surface: Color::Rgb(26, 26, 34),
    alternate_row: Color::Rgb(18, 18, 23),
    highlight: Color::Rgb(44, 38, 69),
    border: Color::Rgb(61, 59, 72),
    text: Color::Rgb(238, 237, 245),
    muted: Color::Rgb(158, 156, 173),
    accent: Color::Rgb(194, 172, 255),
    green: Color::Rgb(120, 222, 171),
    red: Color::Rgb(255, 143, 154),
    amber: Color::Rgb(248, 208, 137),
    chart_track: Color::Rgb(43, 44, 57),
    graph: [
        Color::Rgb(62, 65, 83),
        Color::Rgb(73, 98, 134),
        Color::Rgb(78, 116, 159),
        Color::Rgb(110, 161, 207),
        Color::Rgb(167, 212, 247),
    ],
    pulse: [
        Color::Rgb(87, 160, 124),
        Color::Rgb(92, 169, 131),
        Color::Rgb(104, 191, 147),
        Color::Rgb(115, 213, 164),
        Color::Rgb(120, 222, 171),
    ],
};

const GRAPHITE: Palette = Palette {
    background: Color::Rgb(20, 22, 24),
    surface: Color::Rgb(31, 33, 35),
    alternate_row: Color::Rgb(24, 26, 28),
    highlight: Color::Rgb(54, 58, 62),
    border: Color::Rgb(73, 78, 83),
    text: Color::Rgb(238, 240, 242),
    muted: Color::Rgb(162, 170, 177),
    accent: Color::Rgb(205, 214, 221),
    green: Color::Rgb(151, 217, 177),
    red: Color::Rgb(245, 152, 155),
    amber: Color::Rgb(232, 195, 133),
    chart_track: Color::Rgb(47, 51, 55),
    graph: [
        Color::Rgb(70, 75, 80),
        Color::Rgb(94, 103, 111),
        Color::Rgb(129, 139, 148),
        Color::Rgb(171, 181, 189),
        Color::Rgb(217, 224, 229),
    ],
    pulse: [
        Color::Rgb(104, 155, 124),
        Color::Rgb(112, 169, 134),
        Color::Rgb(125, 189, 150),
        Color::Rgb(141, 208, 167),
        Color::Rgb(151, 217, 177),
    ],
};

const YARU: Palette = Palette {
    background: Color::Rgb(25, 21, 24),
    surface: Color::Rgb(37, 32, 36),
    alternate_row: Color::Rgb(30, 26, 30),
    highlight: Color::Rgb(71, 43, 47),
    border: Color::Rgb(94, 79, 87),
    text: Color::Rgb(246, 236, 232),
    muted: Color::Rgb(186, 170, 174),
    accent: Color::Rgb(255, 138, 96),
    chart_track: Color::Rgb(57, 43, 47),
    graph: [
        Color::Rgb(70, 54, 61),
        Color::Rgb(140, 65, 66),
        Color::Rgb(198, 76, 39),
        Color::Rgb(255, 138, 96),
        Color::Rgb(255, 204, 168),
    ],
    ..GRAPHITE
};

const DISCORD: Palette = Palette {
    background: Color::Rgb(22, 24, 31),
    surface: Color::Rgb(33, 35, 44),
    alternate_row: Color::Rgb(27, 29, 37),
    highlight: Color::Rgb(51, 58, 100),
    border: Color::Rgb(64, 69, 97),
    text: Color::Rgb(239, 241, 255),
    muted: Color::Rgb(166, 173, 197),
    accent: Color::Rgb(145, 158, 255),
    chart_track: Color::Rgb(45, 50, 71),
    graph: [
        Color::Rgb(54, 58, 75),
        Color::Rgb(64, 78, 129),
        Color::Rgb(88, 101, 242),
        Color::Rgb(134, 147, 255),
        Color::Rgb(192, 202, 255),
    ],
    ..DEFAULT
};

const SPOTIFY: Palette = Palette {
    background: Color::Rgb(12, 12, 12),
    surface: Color::Rgb(18, 18, 18),
    alternate_row: Color::Rgb(25, 25, 25),
    highlight: Color::Rgb(25, 57, 38),
    border: Color::Rgb(57, 65, 60),
    text: Color::Rgb(242, 244, 242),
    muted: Color::Rgb(174, 182, 176),
    accent: Color::Rgb(30, 215, 96),
    green: Color::Rgb(105, 227, 151),
    chart_track: Color::Rgb(31, 46, 37),
    graph: [
        Color::Rgb(42, 52, 46),
        Color::Rgb(32, 92, 56),
        Color::Rgb(27, 145, 73),
        Color::Rgb(30, 215, 96),
        Color::Rgb(131, 238, 171),
    ],
    pulse: [
        Color::Rgb(74, 160, 107),
        Color::Rgb(81, 174, 118),
        Color::Rgb(89, 190, 130),
        Color::Rgb(97, 209, 141),
        Color::Rgb(105, 227, 151),
    ],
    ..GRAPHITE
};

const CRIMSON: Palette = Palette {
    background: Color::Rgb(0, 0, 0),
    surface: Color::Rgb(0, 0, 0),
    alternate_row: Color::Rgb(9, 9, 9),
    highlight: Color::Rgb(52, 12, 18),
    border: Color::Rgb(72, 32, 38),
    text: Color::Rgb(245, 241, 242),
    muted: Color::Rgb(164, 147, 151),
    accent: Color::Rgb(255, 69, 81),
    chart_track: Color::Rgb(28, 13, 16),
    graph: [
        Color::Rgb(41, 23, 27),
        Color::Rgb(107, 26, 39),
        Color::Rgb(176, 34, 52),
        Color::Rgb(255, 69, 81),
        Color::Rgb(255, 156, 165),
    ],
    ..GRAPHITE
};

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const MIDNIGHT: Palette = Palette {
    background: rgb(0x101923),
    surface: rgb(0x162433),
    alternate_row: rgb(0x1c2d3e),
    highlight: rgb(0x254459),
    border: rgb(0x425e72),
    text: rgb(0xe8f4fb),
    muted: rgb(0xa4becf),
    accent: rgb(0x83d9fa),
    chart_track: rgb(0x213648),
    graph: [
        rgb(0x314b60),
        rgb(0x3d6b83),
        rgb(0x4e91ad),
        rgb(0x68b8d4),
        rgb(0xa2e8fb),
    ],
    ..DEFAULT
};

const EVERGREEN: Palette = Palette {
    background: rgb(0x121b17),
    surface: rgb(0x192720),
    alternate_row: rgb(0x202e27),
    highlight: rgb(0x304737),
    border: rgb(0x496252),
    text: rgb(0xe9f2e5),
    muted: rgb(0xb1c4b5),
    accent: rgb(0xd1e797),
    chart_track: rgb(0x293a2e),
    graph: [
        rgb(0x3e5143),
        rgb(0x597457),
        rgb(0x749566),
        rgb(0x9db779),
        rgb(0xd1e797),
    ],
    ..DEFAULT
};

const EMBER: Palette = Palette {
    background: rgb(0x1e1714),
    surface: rgb(0x2b211c),
    alternate_row: rgb(0x332720),
    highlight: rgb(0x4e3428),
    border: rgb(0x735343),
    text: rgb(0xfff0e5),
    muted: rgb(0xd4b9a8),
    accent: rgb(0xffac7b),
    chart_track: rgb(0x3b2c25),
    graph: [
        rgb(0x553a2d),
        rgb(0x8d5140),
        rgb(0xb86447),
        rgb(0xe88662),
        rgb(0xffc69f),
    ],
    ..DEFAULT
};

const PAPER: Palette = Palette {
    background: rgb(0xe9edf1),
    surface: rgb(0xfafcfe),
    alternate_row: rgb(0xf0f3f7),
    highlight: rgb(0xdce8fa),
    border: rgb(0x8897ad),
    text: rgb(0x182638),
    muted: rgb(0x4e5d71),
    accent: rgb(0x234b9e),
    green: rgb(0x205c43),
    red: rgb(0x9b2739),
    amber: rgb(0x7b470c),
    chart_track: rgb(0xd3dce9),
    graph: [
        rgb(0xe4eaf1),
        rgb(0xb8cde8),
        rgb(0x81a4d5),
        rgb(0x527cba),
        rgb(0x2853a3),
    ],
    pulse: [
        rgb(0x386a52),
        rgb(0x32674e),
        rgb(0x2c644b),
        rgb(0x266047),
        rgb(0x205c43),
    ],
};

const PORCELAIN: Palette = Palette {
    background: rgb(0xeeeaf4),
    surface: rgb(0xfdfaff),
    alternate_row: rgb(0xf4eff8),
    highlight: rgb(0xece1f8),
    border: rgb(0x9d8bad),
    text: rgb(0x2e223b),
    muted: rgb(0x61516d),
    accent: rgb(0x65389d),
    chart_track: rgb(0xe3d7ed),
    graph: [
        rgb(0xeee5f3),
        rgb(0xd6c0e8),
        rgb(0xb69bd7),
        rgb(0x936ac1),
        rgb(0x663b9a),
    ],
    ..PAPER
};

const SANDSTONE: Palette = Palette {
    background: rgb(0xf0e7d8),
    surface: rgb(0xfffaf0),
    alternate_row: rgb(0xf8efdf),
    highlight: rgb(0xf1deca),
    border: rgb(0xa7917a),
    text: rgb(0x37281f),
    muted: rgb(0x645346),
    accent: rgb(0x8b3a27),
    chart_track: rgb(0xe6d7c2),
    graph: [
        rgb(0xf3e6d5),
        rgb(0xe4c5a8),
        rgb(0xd4a080),
        rgb(0xbc7057),
        rgb(0x923e2d),
    ],
    ..PAPER
};

const MATCHA: Palette = Palette {
    background: rgb(0xe8eee0),
    surface: rgb(0xf8fbf3),
    alternate_row: rgb(0xf0f5e9),
    highlight: rgb(0xdfead2),
    border: rgb(0x8b9b7e),
    text: rgb(0x263327),
    muted: rgb(0x4e604b),
    accent: rgb(0x365a2c),
    chart_track: rgb(0xdbe5d3),
    graph: [
        rgb(0xe8efdf),
        rgb(0xcbdaba),
        rgb(0xa5be88),
        rgb(0x769b60),
        rgb(0x416b35),
    ],
    ..PAPER
};
