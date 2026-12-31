//! What the program knows about a device, whatever brand it is.

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Kind {
    Mouse,
    Keyboard,
    Headset,
    Gamepad,
    Other,
    Computer,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Mouse, Kind::Keyboard, Kind::Headset, Kind::Gamepad, Kind::Other, Kind::Computer];

    pub fn code(self) -> &'static str {
        match self {
            Kind::Mouse => "mouse",
            Kind::Keyboard => "keyboard",
            Kind::Headset => "headset",
            Kind::Gamepad => "gamepad",
            Kind::Other => "other",
            Kind::Computer => "computer",
        }
    }

    pub fn from_code(code: &str) -> Kind {
        Kind::ALL.into_iter().find(|k| k.code() == code).unwrap_or(Kind::Other)
    }

    /// Best guess from a product name, for sources that do not say what the device is.
    pub fn guess(name: &str) -> Kind {
        const WORDS: &[(Kind, &[&str])] = &[
            (
                Kind::Headset,
                &["head", "buds", "pods", "auric", "earphone", "speaker", "soundcore", "wh-", "wf-", "jbl", "hands-free"],
            ),
            (Kind::Gamepad, &["controller", "gamepad", "joy-con", "joystick", "mando", "dualsense", "dualshock", "8bitdo"]),
            (Kind::Keyboard, &["keyboard", "teclado", "keychron", "nuphy", "keys", " kb"]),
            (Kind::Mouse, &["mouse", "ratón", "raton", "trackball", "trackpad", "mx master", "mx anywhere"]),
        ];
        let name = name.to_lowercase();
        WORDS.iter().find(|(_, words)| words.iter().any(|w| name.contains(w))).map_or(Kind::Other, |(kind, _)| *kind)
    }
}

/// How much to trust a percentage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trust {
    /// The device or Windows gave the percentage.
    Exact,
    /// Worked out from the voltage. It moves a little up and down on its own.
    Voltage,
    /// The device only knows a few steps, such as low, medium and high.
    Steps,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    OnBattery,
    Charging,
    Full,
}

/// One answer from one device.
#[derive(Clone, PartialEq, Debug)]
pub struct Reading {
    /// Stable identity, the same in every scan and after a restart.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Percentage, or nothing when the device is off, asleep or out of reach.
    pub level: Option<u8>,
    pub trust: Trust,
    pub power: Power,
    /// False when it may not have a battery at all. It is then only shown once it has given a level.
    pub certain: bool,
    /// Read through its own cable, which has a different product number than its receiver.
    pub wired: bool,
    /// Product number it was read through. Filled in by the scan, not by the drivers.
    pub via: String,
}

impl Reading {
    /// A device that has not answered yet. The functions below add what it says.
    pub fn new(id: String, name: impl Into<String>, kind: Kind) -> Self {
        Reading {
            id,
            name: name.into(),
            kind,
            level: None,
            trust: Trust::Exact,
            power: Power::OnBattery,
            certain: true,
            wired: false,
            via: String::new(),
        }
    }

    pub fn unsure(mut self) -> Self {
        self.certain = false;
        self
    }

    pub fn wired(mut self, wired: bool) -> Self {
        self.wired = wired;
        self
    }

    pub fn level(mut self, percent: u8) -> Self {
        self.level = Some(percent.min(100));
        self
    }

    pub fn power(mut self, power: Power) -> Self {
        self.power = power;
        self
    }

    pub fn charging(self, charging: bool) -> Self {
        self.power(if charging { Power::Charging } else { Power::OnBattery })
    }

    pub fn trust(mut self, trust: Trust) -> Self {
        self.trust = trust;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_common_names() {
        assert_eq!(Kind::guess("WH-1000XM5"), Kind::Headset);
        assert_eq!(Kind::guess("Xbox Wireless Controller"), Kind::Gamepad);
        assert_eq!(Kind::guess("Keychron K2"), Kind::Keyboard);
        assert_eq!(Kind::guess("MX Master 3S"), Kind::Mouse);
        assert_eq!(Kind::guess("Something"), Kind::Other);
    }

    #[test]
    fn codes_round_trip() {
        for kind in Kind::ALL {
            assert_eq!(Kind::from_code(kind.code()), kind);
        }
    }
}
