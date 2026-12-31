//! Keyboards on Evision chips: CHERRY, ATK V75X, VGN N75 Pro and IQUNIX F97.
//!
//! Report 04, of 64 bytes, on FF1C:0092. Command 1A is the battery: the answer has the level in
//! byte 8 and the cable in byte 9 (1 charging, 2 full). Every maker fills bytes 1 and 2 its own
//! way, with a sum or with a number that comes back in the answer.
//!
//! **Do not add keyboards here by their number alone.** 320F:5088 is in many of them, and some
//! type what they are asked as if it were keys, or repeat a key: the ones that call themselves
//! "Wireless Gaming Keyboard" (Rainy 75, ferloom#1061 and #1272, battery-hub#363) and "IQUNIX
//! 2.4GHz" (Octans#298). Wired keyboards of the same vendor have the same collection too.
//!
//! Sources: B1Chat/BatteryWatch and zcmk123/cherry-battery-state (CHERRY), krisgfx9 and ferloom
//! Wireless-Device-Battery-Monitor (drivers/cherry; #1050, #1318), evren-oct/vigil-watt
//! (docs/hardware/brands/cherry.md), wushuai0802/myfinder-device-battery#482 (MX 2.0S WL Pro) and
//! HeyOkay/HaloBattery (docs/protocols.md, "ATK V75X" and "VGN N75 PRO").

use super::polite::{self, Answer};
use super::{Driver, id_of};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "evision", supports, read };

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Cherry,
    /// The CHERRY MX 2.0S.
    Cherry2,
    /// With a number that comes back.
    Atk,
    Iqunix,
}
use Style::*;

struct Keyboard {
    name: &'static str,
    vendor: u16,
    receiver: u16,
    /// Product number with the cable in, if it is known to answer there.
    cable: Option<u16>,
    /// What it must call itself, with the receiver and with the cable, when others use its numbers.
    labels: Option<[&'static str; 2]>,
    style: Style,
}

const fn cherry(name: &'static str, receiver: u16, cable: Option<u16>, style: Style) -> Keyboard {
    Keyboard { name, vendor: 0x046a, receiver, cable, labels: None, style }
}

const KEYBOARDS: &[Keyboard] = &[
    cherry("CHERRY MX 3.0S Wireless", 0x00ea, Some(0x00e3), Cherry),
    cherry("CHERRY MX 8.3", 0x01db, Some(0x01da), Cherry),
    cherry("CHERRY MX-LP 2.1 Compact Wireless", 0x01b7, Some(0x01b2), Cherry),
    cherry("CHERRY PIXIU 75", 0x01e4, Some(0x01e2), Cherry),
    cherry("CHERRY MX 2.0S Wireless", 0x01ac, None, Cherry2),
    cherry("CHERRY MX 2.0S WL Pro", 0x01e0, Some(0x01de), Cherry2),
    Keyboard {
        name: "ATK V75X",
        vendor: 0x320f,
        receiver: 0x5088,
        cable: Some(0x5055),
        labels: Some(["ATK V75X 2.4G Dongle", "ATK V75X"]),
        style: Atk,
    },
    Keyboard {
        name: "VGN N75 Pro",
        vendor: 0x320f,
        receiver: 0x5088,
        cable: None,
        labels: Some(["VGN N75 PRO 2.4G Dongle", ""]),
        style: Atk,
    },
    Keyboard {
        name: "IQUNIX F97",
        vendor: 0x320f,
        receiver: 0x5048,
        cable: None,
        labels: Some(["IQUNIX Receiver", ""]),
        style: Iqunix,
    },
];

/// The keyboard, and whether it is on its cable.
fn known(device: &HidDevice) -> Option<(&'static Keyboard, bool)> {
    KEYBOARDS.iter().find_map(|k| {
        let wired = k.cable == Some(device.product);
        let right = device.vendor == k.vendor && (wired || device.product == k.receiver);
        let named = k.labels.is_none_or(|labels| device.label.trim() == labels[usize::from(wired)]);
        (right && named).then_some((k, wired))
    })
}

fn talks(c: &Collection) -> bool {
    c.caps.page == 0xff1c && c.caps.usage == 0x92 && (c.caps.input, c.caps.output, c.caps.feature) == (64, 64, 0)
}

fn supports(device: &HidDevice) -> bool {
    device.bus == Bus::Usb && known(device).is_some() && device.has(talks)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some((keyboard, wired)) = known(device) else { return Vec::new() };
    let blank = Reading::new(id_of(keyboard.vendor, keyboard.receiver), keyboard.name, Kind::Keyboard).wired(wired);
    polite::read(device, polite::USUAL, blank.clone(), |_| {
        let Some(mut port) = device.open(Access::Talk, talks) else { return Answer::Off };
        match ask(&mut *port, keyboard.style) {
            Some((level, power)) => Answer::Is(blank.level(level).power(power)),
            None => Answer::Silence,
        }
    })
}

/// Marks our questions among those of the maker's program.
const OURS: u8 = 0xab;

fn ask(port: &mut dyn Port, style: Style) -> Option<(u8, Power)> {
    let question: &[u8] = match style {
        Cherry => &[4, 0x72, 0, 0x1a, 3, 0, 0, 0x55],
        Cherry2 => &[4, 0x20, 0, 0x1a, 6],
        Atk => &[4, OURS, 1, 0x1a],
        Iqunix => &[4, 0, 0, 0x1a],
    };
    let accept = |answer: &[u8]| {
        // The question may come back first, with a level of zero, or with AA in place of 1A.
        let [4, a, b, 0x1a, c, d, e, _, level @ 1..=100, cable @ 0..=2, ..] = *answer else { return None };
        let ours = match style {
            Cherry => true,
            Cherry2 => (a, b, c, d, e) == (0x20, 0, 6, 0, 0),
            Atk => (a, b, d, e) == (OURS, 1, 0, 0),
            Iqunix => (a, b) == (0, 0),
        };
        let power = match cable {
            _ if style == Iqunix => Power::OnBattery, // always 1
            0 => Power::OnBattery,
            2 if level == 100 => Power::Full,
            _ => Power::Charging,
        };
        ours.then_some((level, power))
    };
    // The MX 2.0S takes its time.
    hid::ask(port, question, Duration::from_millis(if style == Cherry2 { 1000 } else { 600 }), accept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*, fake::hex};

    const CAPS: Caps = Caps { page: 0xff1c, usage: 0x92, input: 64, output: 64, feature: 0 };

    fn device(vendor: u16, product: u16, label: &str, steps: &[Step]) -> HidDevice {
        let mut device = fake::device(vendor, product, CAPS, steps);
        device.label = label.into();
        device
    }

    /// What real keyboards said.
    #[test]
    fn reads_real_keyboards() {
        for (product, question, answer, expected) in [
            (0x01da, "04 72 00 1a 03 00 00 55", "04 72 00 1a 03 00 00 55 0f 01", ("046a:01db", 15, Power::Charging)),
            (0x01b7, "04 72 00 1a 03 00 00 55", "04 72 00 1a 03 00 00 55 21 00", ("046a:01b7", 33, Power::OnBattery)),
            (0x01e0, "04 20 00 1a 06", "04 20 00 1a 06 00 00 00 37 00", ("046a:01e0", 55, Power::OnBattery)),
            (0x01e0, "04 20 00 1a 06", "04 20 00 1a 06 00 00 00 3a 01", ("046a:01e0", 58, Power::Charging)),
            (0x01de, "04 20 00 1a 06", "04 20 00 1a 06 00 00 00 3f 01", ("046a:01e0", 63, Power::Charging)),
        ] {
            let steps = [
                Write(hex(question)),
                Input(hex(question)), // it comes back
                Input(hex("04 aa 00 aa 00 00 00 00 40 00")),
                Input(hex(answer)),
            ];
            let device = device(0x046a, product, "", &steps);
            assert!(supports(&device));
            let reading = &read(&device)[0];
            assert_eq!((&*reading.id, reading.level.unwrap(), reading.power), expected);
            assert_eq!(reading.wired, [0x01da, 0x01de].contains(&product));
        }
    }

    #[test]
    fn numbers_come_back() {
        let steps = [
            Write(hex("04 ab 01 1a")),
            Input(hex("04 01 7b 1a 00 00 00 00 3c 01")), // for ATK's program
            Input(hex("04 ab 01 1a 00 00 00 00 3e 00")),
        ];
        let reading = &read(&device(0x320f, 0x5088, "ATK V75X 2.4G Dongle", &steps))[0];
        assert_eq!((&*reading.name, reading.level, reading.power), ("ATK V75X", Some(62), Power::OnBattery));
        // The one of IQUNIX does not give it back, and byte 9 is always 1.
        let steps = [Write(hex("04 00 00 1a")), Input(hex("04 00 00 1a 00 00 00 01 3a 01"))];
        let reading = &read(&device(0x320f, 0x5048, "IQUNIX Receiver", &steps))[0];
        assert_eq!((reading.level, reading.power), (Some(58), Power::OnBattery));
    }

    #[test]
    fn a_keyboard_that_sleeps_has_no_level() {
        for answer in [Silence, Input(hex("04 20 00 ff 06 00 00 00 37 00")), Input(hex("04 20 00 1a 06 00 00 00 65 00"))] {
            let device = device(0x046a, 0x01ac, "", &[Write(hex("04 20 00 1a 06")), answer]);
            assert_eq!(read(&device)[0].level, None);
        }
    }

    #[test]
    fn never_asks_the_dangerous_ones() {
        for k in KEYBOARDS {
            let labels = k.labels.unwrap_or_default();
            assert!(supports(&device(k.vendor, k.receiver, labels[0], &[])), "{}", k.name);
            assert!(k.cable.is_none_or(|cable| supports(&device(k.vendor, cable, labels[1], &[]))), "{}", k.name);
            let same = |o: &&Keyboard| (o.vendor, o.receiver, o.labels) == (k.vendor, k.receiver, k.labels) || o.name == k.name;
            assert_eq!(KEYBOARDS.iter().filter(same).count(), 1);
        }
        for (product, label) in [
            (0x504a, "GMMK 2"), // wired
            (0x504a, ""),
            (0x5088, "Wireless Gaming Keyboard"),
            (0x5055, "Wireless Gaming Keyboard"),
            (0x5088, "IQUNIX 2.4GHz"),
            (0x5088, "ATK V75X"),
            (0x5088, ""),
            (0, "IQUNIX Receiver"),
            (0, ""),
        ] {
            assert!(!supports(&device(0x320f, product, label, &[])), "{product:04x} {label}");
        }
        assert!(!supports(&device(0x046a, 0, "", &[])));
        assert!(!supports(&fake::device(0x046a, 0x01db, Caps { input: 9, output: 9, ..CAPS }, &[])));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..device(0x046a, 0x01db, "", &[]) }));
    }
}
