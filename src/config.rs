//! The user's choices and what is remembered of each device, in one small text file.

use crate::brand;
use crate::i18n::Language;
use crate::model::{Kind, Reading, Trust};
use crate::trend::Trend;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Options that are a list of values with a fixed name in the file, each with its default value.
macro_rules! choices {
    ($($(#[$note:meta])* $name:ident = $default:ident { $($value:ident = $code:literal),+ $(,)? })+) => {
        $($(#[$note])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum $name { $($value),+ }
        impl Default for $name {
            fn default() -> Self { $name::$default }
        }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$value),+];
            pub fn code(self) -> &'static str { match self { $($name::$value => $code),+ } }
            pub fn from_code(code: &str) -> Option<Self> { Self::ALL.iter().copied().find(|v| v.code() == code) }
        })+
    };
}

choices! {
    /// How the list of devices looks.
    View = Bars {
        Bars = "bars", Compact = "compact", Rings = "rings",
        Batteries = "batteries", Fill = "fill", Numbers = "numbers",
    }
    Theme = System {
        System = "system", Light = "light", Dark = "dark",
        Black = "black", Midnight = "midnight", Forest = "forest",
        Plum = "plum", Sand = "sand", Rose = "rose",
    }
    /// Colour of a healthy battery. The themes that have none of their own take the one of Windows.
    Tint = Theme {
        Windows = "windows", Theme = "theme", Blue = "blue", Green = "green",
        Purple = "purple", Pink = "pink", Orange = "orange", Plain = "plain",
    }
    /// Drawing next to the clock.
    IconStyle = Battery { Battery = "battery", Number = "number", Ring = "ring", Device = "device" }
    /// Size of the panel.
    Size = Normal { Small = "small", Normal = "normal", Large = "large", Huge = "huge" }
    /// Text under the name of each device.
    Detail = Full { Full = "full", Short = "short", None = "none" }
    Order = Kind { Kind = "kind", Level = "level", Name = "name" }
}

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.9,
            Size::Normal => 1.0,
            Size::Large => 1.15,
            Size::Huge => 1.3,
        }
    }
}

/// Which battery the icon next to the clock shows.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum IconSource {
    #[default]
    Lowest,
    /// One icon for each device.
    Each,
    Device(String),
}

/// A device seen at least once.
#[derive(Clone, PartialEq, Debug)]
pub struct Known {
    pub id: String,
    pub name: String,
    /// Name given by the user.
    pub alias: Option<String>,
    pub kind: Kind,
    /// Not shown, and not asked either.
    pub hidden: bool,
    /// Product numbers it was read through, such as "1532:00c1". A mouse has one for its
    /// receiver and another one for its cable.
    pub via: Vec<String>,
    pub level: Option<u8>,
    pub trust: Trust,
    /// When the level was read, in seconds since 1970.
    pub seen: u64,
    pub trend: Trend,
}

impl From<&Reading> for Known {
    fn from(reading: &Reading) -> Self {
        Known {
            id: reading.id.clone(),
            name: reading.name.clone(),
            alias: None,
            kind: reading.kind,
            hidden: false,
            via: Some(reading.via.clone()).filter(|via| !via.is_empty()).into_iter().collect(),
            level: None,
            trust: reading.trust,
            seen: 0,
            trend: Trend::default(),
        }
    }
}

impl Known {
    /// A reading without an answer, for a device that is not connected.
    pub fn as_reading(&self) -> Reading {
        Reading::new(self.id.clone(), self.name.clone(), self.kind).trust(self.trust)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub view: View,
    pub theme: Theme,
    pub tint: Tint,
    /// Let what is behind the panel show through, blurred.
    pub glass: bool,
    pub size: Size,
    pub detail: Detail,
    pub order: Order,
    pub icon: IconStyle,
    pub icon_source: IconSource,
    /// Warn at this percentage. Zero means never.
    pub low: u8,
    /// Tell when a battery is full.
    pub full: bool,
    /// Minutes between checks with the panel closed. Zero means only when it opens.
    pub every: u16,
    pub language: Option<Language>,
    /// The advice about dragging the icon to the taskbar was read.
    pub tip_seen: bool,
    pub devices: Vec<Known>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            view: View::default(),
            theme: Theme::default(),
            tint: Tint::default(),
            glass: true,
            size: Size::default(),
            detail: Detail::default(),
            order: Order::default(),
            icon: IconStyle::default(),
            icon_source: IconSource::default(),
            low: 15,
            full: false,
            every: 5,
            language: None,
            tip_seen: false,
            devices: Vec::new(),
        }
    }
}

pub const LOW_LEVELS: &[u8] = &[0, 10, 15, 20, 30];
pub const INTERVALS: &[u16] = &[1, 5, 15, 30, 0];

/// Devices not seen for this long are forgotten.
const FORGET_AFTER: u64 = 400 * 24 * 3600;

impl Config {
    /// `settings.ini` next to the program if it exists (portable use), otherwise in the user's folder.
    fn path() -> Option<PathBuf> {
        let portable = std::env::current_exe().ok()?.with_file_name("settings.ini");
        if portable.is_file() {
            return Some(portable);
        }
        // Made-up devices never reach the real settings.
        #[cfg(debug_assertions)]
        if std::env::var_os("DEMO").is_some() {
            return None;
        }
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join(brand::NAME).join("settings.ini"))
    }

    /// Whether the program has been used before.
    pub fn exists() -> bool {
        Self::path().is_some_and(|path| path.is_file())
    }

    /// Leave nothing behind when the program is uninstalled.
    pub fn erase() {
        if let Some(path) = Self::path() {
            _ = std::fs::remove_file(&path);
            // Only goes if it is empty.
            _ = path.parent().map(std::fs::remove_dir);
        }
    }

    pub fn load() -> Self {
        let bytes = Self::path().and_then(|path| std::fs::read(path).ok()).unwrap_or_default();
        Self::parse(&String::from_utf8_lossy(&bytes))
    }

    /// Write a new file and put it in place of the old one, so that a power cut never leaves half a file.
    pub fn save(&self) -> bool {
        let Some(path) = Self::path() else { return false };
        let draft = path.with_extension("tmp");
        path.parent().is_some_and(|folder| std::fs::create_dir_all(folder).is_ok())
            && write_to_disk(&draft, &self.to_text()).is_ok()
            && std::fs::rename(&draft, &path).is_ok()
    }

    pub fn device(&self, id: &str) -> Option<&Known> {
        self.devices.iter().find(|d| d.id == id)
    }

    /// Make sure there is a place to write things about a device.
    pub fn remember(&mut self, reading: &Reading) {
        if self.device(&reading.id).is_none() {
            self.devices.push(Known::from(reading));
        }
    }

    pub fn device_mut(&mut self, id: &str) -> Option<&mut Known> {
        self.devices.iter_mut().find(|d| d.id == id)
    }

    fn to_text(&self) -> String {
        let mut text = String::from("[options]\r\n");
        let mut put = |key: &str, value: &str| _ = write!(text, "{key}={value}\r\n");
        put("view", self.view.code());
        put("theme", self.theme.code());
        put("tint", self.tint.code());
        put("glass", if self.glass { "1" } else { "0" });
        put("size", self.size.code());
        put("detail", self.detail.code());
        put("order", self.order.code());
        put("icon", self.icon.code());
        put(
            "icon_source",
            match &self.icon_source {
                IconSource::Lowest => "lowest",
                IconSource::Each => "each",
                IconSource::Device(id) => id,
            },
        );
        put("low", &self.low.to_string());
        put("full", if self.full { "1" } else { "0" });
        put("every", &self.every.to_string());
        put("language", self.language.map_or("system", |l| l.code()));
        put("tip_seen", if self.tip_seen { "1" } else { "0" });
        for device in &self.devices {
            _ = write!(text, "\r\n[device {}]\r\n", device.id);
            let mut put = |key: &str, value: &str| _ = write!(text, "{key}={}\r\n", value.replace(['\r', '\n'], " "));
            put("name", &device.name);
            if let Some(alias) = &device.alias {
                put("alias", alias);
            }
            put("kind", device.kind.code());
            if device.hidden {
                put("hidden", "1");
            }
            if !device.via.is_empty() {
                put("via", &device.via.join(" "));
            }
            if let Some(level) = device.level {
                put("level", &level.to_string());
            }
            match device.trust {
                Trust::Exact => {}
                Trust::Voltage => put("from", "voltage"),
                Trust::Steps => put("from", "steps"),
            }
            put("seen", &device.seen.to_string());
            put("use", &device.trend.to_text());
        }
        text
    }

    /// Reads whatever it understands and ignores the rest, so an odd file never stops the program.
    fn parse(text: &str) -> Self {
        let mut config = Config::default();
        let mut in_options = false;
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                in_options = section == "options";
                if let Some(id) = section.strip_prefix("device ").filter(|id| !id.is_empty()) {
                    config.devices.push(Known {
                        id: id.to_string(),
                        name: String::new(),
                        alias: None,
                        kind: Kind::Other,
                        hidden: false,
                        via: Vec::new(),
                        level: None,
                        trust: Trust::Exact,
                        seen: 0,
                        trend: Trend::default(),
                    });
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            if in_options {
                config.option(key, value);
            } else if let Some(device) = config.devices.last_mut() {
                match key {
                    "name" => device.name = value.to_string(),
                    "alias" => device.alias = Some(value.to_string()).filter(|a| !a.is_empty()),
                    "kind" => device.kind = Kind::from_code(value),
                    "hidden" => device.hidden = value == "1",
                    "via" => device.via = value.split(' ').filter(|v| !v.is_empty()).map(str::to_string).collect(),
                    "level" => device.level = value.parse().ok().filter(|l| *l <= 100),
                    "from" if value == "voltage" => device.trust = Trust::Voltage,
                    "from" if value == "steps" => device.trust = Trust::Steps,
                    "seen" => device.seen = value.parse().unwrap_or(0),
                    "use" => device.trend = Trend::from_text(value).unwrap_or_default(),
                    // From version 1.0.0, where it was wrong for the ones that only give their voltage.
                    "trend" if device.trust != Trust::Voltage => {
                        device.trend = Trend::from_first_version(value).unwrap_or_default();
                    }
                    _ => {}
                }
            }
        }
        let now = crate::win::now();
        config.devices.retain(|d| !d.name.is_empty() && (d.hidden || d.alias.is_some() || d.seen + FORGET_AFTER > now));
        config
    }

    fn option(&mut self, key: &str, value: &str) {
        match key {
            "view" => self.view = View::from_code(value).unwrap_or_default(),
            "theme" => self.theme = Theme::from_code(value).unwrap_or_default(),
            "tint" => self.tint = Tint::from_code(value).unwrap_or_default(),
            "glass" => self.glass = value == "1",
            "size" => self.size = Size::from_code(value).unwrap_or_default(),
            "detail" => self.detail = Detail::from_code(value).unwrap_or_default(),
            "order" => self.order = Order::from_code(value).unwrap_or_default(),
            "icon" => self.icon = IconStyle::from_code(value).unwrap_or_default(),
            "icon_source" => {
                self.icon_source = match value {
                    "lowest" | "" => IconSource::Lowest,
                    "each" => IconSource::Each,
                    id => IconSource::Device(id.to_string()),
                }
            }
            "low" => self.low = value.parse().ok().filter(|v| *v <= 90).unwrap_or(self.low),
            "full" => self.full = value == "1",
            "every" => self.every = value.parse().ok().filter(|v| *v <= 1440).unwrap_or(self.every),
            "language" => self.language = Language::from_code(value),
            "tip_seen" => self.tip_seen = value == "1",
            _ => {}
        }
    }
}

/// Does not come back until the disk has it. Otherwise a power cut can leave the new name with nothing but zeros inside.
fn write_to_disk(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Config {
        Config {
            view: View::Rings,
            theme: Theme::Light,
            tint: Tint::Purple,
            glass: false,
            size: Size::Large,
            detail: Detail::Short,
            order: Order::Level,
            icon: IconStyle::Number,
            icon_source: IconSource::Device("1532:00c1".into()),
            low: 20,
            full: true,
            every: 0,
            language: Some(Language::En),
            tip_seen: true,
            devices: vec![Known {
                id: "1532:00c1".into(),
                name: "Razer Viper V3 Pro".into(),
                alias: Some("Ratón = el bueno".into()),
                kind: Kind::Mouse,
                hidden: true,
                via: vec!["1532:00c1".into(), "1532:00c0".into()],
                level: Some(27),
                trust: Trust::Voltage,
                seen: crate::win::now(),
                trend: Trend::from_text("27 120 9.5 3600").unwrap(),
            }],
        }
    }

    #[test]
    fn everything_survives_being_saved() {
        assert_eq!(Config::parse(&sample().to_text()), sample());
        assert_eq!(Config::parse(&Config::default().to_text()), Config::default());
    }

    #[test]
    fn the_file_of_the_first_version_is_understood() {
        let now = crate::win::now();
        let text = format!(
            "[device a]\nname=A\nlevel=73\nfrom=voltage\nseen={now}\ntrend=73 0 157 26\n\
             [device b]\nname=B\nlevel=19\nseen={now}\ntrend=19 1119 980 4\n"
        );
        let config = Config::parse(&text);
        assert_eq!(config.devices[0].trend, Trend::default());
        assert_eq!(config.devices[1].trend.left(19, false), Some(19 * 980));
    }

    #[test]
    fn a_broken_file_gives_the_defaults() {
        assert_eq!(Config::parse(""), Config::default());
        assert_eq!(Config::parse("=\n[\n]\n[device ]\nlevel=300\n[options]\nview=??\nlow=250\nevery=x\n"), Config::default());
    }

    #[test]
    fn line_breaks_in_names_cannot_forge_options() {
        let mut config = sample();
        config.devices[0].name = "x\r\n[options]\r\nlow=0".into();
        assert_eq!(Config::parse(&config.to_text()).low, 20);
    }
}
