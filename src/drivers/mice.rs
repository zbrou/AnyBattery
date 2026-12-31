//! What the platforms behind many brands of mice have in common: tables that say which mouse
//! has each product number, and names for the ones that are in no table.
//!
//! A few factories make the electronics for dozens of brands, and one receiver often comes with
//! several mice. The receiver does not say which one it has, so those are called by what the
//! receiver says about itself, or just by their brand.

use super::{id, id_of};
use crate::hid::{Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading};
use std::sync::{Mutex, PoisonError};

/// A mouse with the numbers of its receiver and of its own cable, vendor and product together.
/// A zero is a number that nobody has seen yet.
///
/// A mouse that comes with several receivers has a line for each of them, all with the same
/// name, and is the same mouse in all. Without a name, several brands use that number.
pub struct Mouse {
    receiver: u32,
    cable: u32,
    name: &'static str,
}

pub const fn mouse(receiver: u32, cable: u32, name: &'static str) -> Mouse {
    Mouse { receiver, cable, name }
}

/// Vendor and product of a device, as the tables have them.
pub fn number(device: &HidDevice) -> u32 {
    (device.vendor as u32) << 16 | device.product as u32
}

/// The reading of a mouse that is in the table, still without its level. Only by USB: Windows
/// already knows the level of the ones that are connected by bluetooth.
pub fn known(table: &[Mouse], device: &HidDevice) -> Option<Reading> {
    let number = number(device);
    let mouse = find(table, number).filter(|_| device.bus == Bus::Usb)?;
    let name = match mouse.name.strip_suffix(" wireless mouse") {
        _ if mouse.name.is_empty() => called(device, ""),
        Some(brand) => called(device, brand),
        None => mouse.name.to_string(),
    };
    Some(Reading::new(identity(table, mouse), name, Kind::Mouse).wired(mouse.cable == number))
}

/// Same for the mouse that a receiver says it has, which goes by the number of its cable.
pub fn paired(table: &[Mouse], number: u32) -> Option<Reading> {
    let mouse = find(table, number).filter(|m| !m.name.is_empty())?;
    Some(Reading::new(identity(table, mouse), mouse.name, Kind::Mouse))
}

fn find(table: &[Mouse], number: u32) -> Option<&Mouse> {
    table.iter().find(|m| number != 0 && (m.receiver == number || m.cable == number))
}

/// Some receivers come with several mice, and only know which one they have while it is awake. `said`
/// has the identity and the name of that mouse. When nobody says it, it is still the last one.
pub fn remembered(mut reading: Reading, said: Option<Reading>) -> Reading {
    static LAST: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(said) = said {
        last.retain(|(receiver, ..)| *receiver != reading.id);
        last.push((reading.id.clone(), said.id, said.name));
    }
    if let Some((_, id, name)) = last.iter().find(|(receiver, ..)| *receiver == reading.id) {
        (reading.id, reading.name) = (id.clone(), name.clone());
    }
    reading
}

/// The number of its first receiver, or of its cable when no receiver is known.
fn identity(table: &[Mouse], mouse: &Mouse) -> String {
    let first = table.iter().find(|m| m.name == mouse.name && !m.name.is_empty()).unwrap_or(mouse);
    let number = if first.receiver == 0 { first.cable } else { first.receiver };
    id_of((number >> 16) as u16, number as u16)
}

/// A USB device with the pointer of a mouse, and not one that waits for new firmware: there, a
/// question could mean something else.
pub fn is_mouse(device: &HidDevice) -> bool {
    let label = device.label.to_lowercase();
    let loader = ["boot", "dfu", "firmware", "update", "upgrade"].iter().any(|word| label.contains(word));
    !loader && device.bus == Bus::Usb && device.has(|c| (c.caps.page, c.caps.usage) == (0x0001, 0x0002))
}

/// The reading of a device that speaks like the mice of a platform but is in no table.
pub fn unknown(device: &HidDevice, brand: &str) -> Reading {
    Reading::new(id(device), called(device, brand), Kind::Mouse).unsure()
}

/// Name for a mouse whose number says little: what the device calls itself, without the words
/// that only say that it is a receiver, and with the brand in front.
pub fn called(device: &HidDevice, brand: &str) -> String {
    const EMPTY_WORDS: &[&str] = &[
        "wireless",
        "receiver",
        "dongle",
        "mouse",
        "gaming",
        "device",
        "usb",
        "hid",
        "optical",
        "dual",
        "mode",
        "3-mode",
        "dual-mode",
        "2.4g",
        "2.4ghz",
        "1k",
        "2k",
        "4k",
        "8k",
        "nano",
        "nk",
        "nearlink",
        "nordicmouse",
        "compx",
        "cx",
        "dongle-l",
        "dongle-h",
        "dongle-m",
        "wireless-receiver",
    ];
    let words: Vec<&str> =
        device.label.split_whitespace().filter(|w| !EMPTY_WORDS.contains(&w.to_lowercase().as_str())).collect();
    let said = words.join(" ");
    let branded = said.to_lowercase().contains(&brand.to_lowercase());
    match (words.len(), brand) {
        (0, "") => "Wireless mouse".into(),
        (0, _) => format!("{brand} wireless mouse"),
        // A single word is the brand itself.
        (1, _) if branded => format!("{said} wireless mouse"),
        _ if branded => said,
        _ => format!("{brand} {said}"),
    }
}

/// Ask in the only collection that matters and complete the reading with the answer.
pub fn ask(
    device: &HidDevice,
    reading: Reading,
    access: Access,
    control: impl Fn(&Collection) -> bool,
    question: impl FnOnce(&mut dyn Port) -> Option<(u8, Power)>,
) -> Vec<Reading> {
    let found = device.open(access, control).and_then(|mut port| question(&mut *port));
    vec![match found {
        Some((level, power)) => reading.level(level).power(power),
        None => reading,
    }]
}

/// Mice go on saying that they charge when there is nothing left to charge.
pub fn power(charging: bool, level: u8) -> Power {
    match charging {
        false => Power::OnBattery,
        true if level >= 100 => Power::Full,
        true => Power::Charging,
    }
}

/// Mistakes in a table: a number that is two different mice, or both a receiver and a cable.
#[cfg(test)]
pub fn check(table: &[Mouse]) {
    for (i, a) in table.iter().enumerate() {
        assert!(a.receiver != 0 || a.cable != 0, "a line without numbers");
        assert!(a.receiver != a.cable, "{:08x} is a receiver and a cable", a.cable);
        for b in &table[i + 1..] {
            let same = |x: u32, y: u32| x != 0 && x == y;
            assert!(!same(a.receiver, b.cable) && !same(a.cable, b.receiver), "{}: receiver and cable mixed up", a.name);
            assert!(!same(a.receiver, b.receiver) || a.cable != b.cable, "{:08x} is twice", a.receiver);
            if same(a.receiver, b.receiver) || same(a.cable, b.cable) {
                assert!(a.name == b.name && !a.name.is_empty(), "{:08x} {:08x} has two names", a.receiver, a.cable);
            }
        }
    }
}

/// Bytes as the captures write them: `08 04 00`.
#[cfg(test)]
pub fn hex(text: &str) -> Vec<u8> {
    text.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake};

    const TABLE: &[Mouse] = &[
        mouse(0x1111_0001, 0x1111_0009, "Acme One"),
        mouse(0x1111_0002, 0x1111_0009, "Acme One"),
        mouse(0x1111_0003, 0x2222_0003, ""),
        mouse(0, 0x1111_0004, "Acme wireless mouse"),
    ];

    fn device(vendor: u16, product: u16, label: &str) -> HidDevice {
        HidDevice { label: label.into(), ..fake::device(vendor, product, Caps::default(), &[]) }
    }

    #[test]
    fn one_mouse_has_one_identity() {
        check(TABLE);
        for (product, wired) in [(1, false), (2, false), (9, true)] {
            let reading = known(TABLE, &device(0x1111, product, "")).unwrap();
            assert_eq!((reading.id.as_str(), reading.name.as_str(), reading.wired), ("1111:0001", "Acme One", wired));
        }
        let cable = known(TABLE, &device(0x2222, 3, "Other 2.4G Dual Mode Mouse")).unwrap();
        assert_eq!((cable.id.as_str(), cable.name.as_str(), cable.wired), ("1111:0003", "Other wireless mouse", true));
        assert!(known(TABLE, &device(0x1111, 7, "")).is_none());
        assert!(known(TABLE, &device(0, 0, "")).is_none(), "a zero is a missing number");
    }

    #[test]
    fn receivers_do_not_give_their_name_to_the_mouse() {
        for (label, brand, name) in [
            ("2.4G Wireless Receiver", "", "Wireless mouse"),
            ("Wireless mouse 8k NANO dongle-L", "ATK", "ATK wireless mouse"),
            ("ATK Mouse 8K Dongle", "ATK", "ATK wireless mouse"),
            ("SCYROX 8K Dongle", "", "SCYROX wireless mouse"),
            ("VGN Dragonfly 4K Receiver", "", "VGN Dragonfly"),
            ("Quasar 3WL", "HATOR", "HATOR Quasar 3WL"),
            ("ATK F1 PRO", "ATK", "ATK F1 PRO"),
            ("", "Pulsar", "Pulsar wireless mouse"),
        ] {
            assert_eq!(called(&device(1, 2, label), brand), name);
        }
        assert_eq!(known(TABLE, &device(0x1111, 4, "Acme Two 4K Dongle")).unwrap().name, "Acme Two");
    }

    #[test]
    fn every_platform_is_registered() {
        for name in [
            "compx",
            "atk",
            "areson",
            "glorious",
            "drivercore",
            "sinowealth",
            "attackshark",
            "rapoo",
            "nordic",
            "evision_mouse",
            "mchose_mouse",
            "vaxee",
            "incott",
            "ninjutso",
            "telink",
            "pulsar",
            "xctech",
            "endgame",
            "enthusiast",
            "royuan_mouse",
        ] {
            assert_eq!(super::super::DRIVERS.iter().filter(|d| d.name == name).count(), 1, "{name}");
        }
    }

    #[test]
    fn a_receiver_keeps_the_name_of_its_mouse() {
        let receiver = || Reading::new("test:1".into(), "Wireless mouse", Kind::Mouse).wired(true);
        assert_eq!(remembered(receiver(), None), receiver());
        let mouse = Reading::new("test:2".into(), "Pulsar X3", Kind::Mouse);
        for said in [Some(mouse.clone()), None] {
            assert_eq!(remembered(receiver(), said), mouse.clone().wired(true));
        }
        let other = Reading::new("test:3".into(), "Pulsar X2A V3", Kind::Mouse);
        assert_eq!(remembered(receiver(), Some(other)).name, "Pulsar X2A V3");
    }

    /// Every platform, with one of its mice and the collections it is known by.
    #[test]
    fn only_by_usb() {
        let caps = |page, usage, input, output, feature| Caps { page, usage, input, output, feature };
        let pointer = caps(1, 2, 8, 0, 0);
        for (vendor, product, all) in [
            (0x3554, 0xf55d, &[caps(0xff02, 2, 17, 17, 0)][..]),
            (0x3554, 0x0001, &[pointer, caps(0xff02, 2, 17, 17, 0), caps(0xff04, 2, 0, 0, 8)]),
            (0x373b, 0x1216, &[pointer, caps(0xff05, 1, 64, 64, 0)]),
            (0x25a7, 0xfa07, &[caps(0xff02, 2, 0, 0, 17), caps(0xff01, 0, 17, 0, 0)]),
            (0x25a7, 0x0001, &[caps(0xff02, 2, 0, 0, 17), caps(0xff01, 0, 17, 0, 0)]),
            (0x258a, 0x2022, &[caps(0xffff, 0, 0, 0, 65)]),
            (0x37b0, 0x0001, &[pointer, caps(0xffff, 0, 0, 0, 65)]),
            (0x258a, 0x002f, &[caps(0xff00, 1, 0, 0, 8)]),
            (0x1d57, 0xfa60, &[caps(0x000a, 0, 5, 0, 0)]),
            (0x24ae, 0x1417, &[pointer, caps(0xff00, 2, 19, 19, 0)]),
            (0x1915, 0x0723, &[pointer, caps(0xff0a, 1, 65, 65, 0)]),
            (0x320f, 0x226f, &[caps(0xff1c, 0x92, 64, 64, 0)]),
            (0x5253, 0x1020, &[caps(0xff01, 1, 0, 0, 65)]),
            (0x3057, 0x2001, &[caps(0xff05, 1, 0, 0, 64)]),
            (0x093a, 0x522c, &[caps(0xff05, 1, 32, 0, 32)]),
            (0x1915, 0xae1c, &[caps(0xffa0, 1, 0, 0, 32)]),
            (0x248a, 0xff4c, &[caps(0x008c, 1, 33, 33, 1001)]),
            (0x3710, 0x5402, &[caps(0xffff, 1, 65, 65, 65)]),
            (0x249a, 0x5c2f, &[caps(1, 0, 33, 33, 0)]),
            (0x3367, 0x1970, &[caps(0xff01, 2, 0, 0, 1041)]),
            (0x04a5, 0x8006, &[caps(0xff00, 1, 65, 65, 0)]),
            (0x3151, 0x402d, &[caps(0xffff, 2, 0, 0, 65)]),
        ] {
            let mut device = fake::device_with(vendor, product, all, &[]);
            let claims = |device: &HidDevice| super::super::DRIVERS.iter().filter(|d| (d.supports)(device)).count();
            assert_eq!(claims(&device), 1, "{vendor:04x}:{product:04x}");
            device.bus = Bus::Bluetooth;
            assert_eq!(claims(&device), 0, "{vendor:04x}:{product:04x} by bluetooth");
        }
    }

    #[test]
    fn loaders_are_not_mice() {
        let pointer = Caps { page: 1, usage: 2, input: 8, output: 0, feature: 0 };
        let mut device = fake::device(1, 2, pointer, &[]);
        assert!(is_mouse(&device));
        device.label = "Mouse Bootloader".into();
        assert!(!is_mouse(&device));
        assert!(!is_mouse(&fake::device(1, 2, Caps { usage: 6, ..pointer }, &[])));
    }

    #[test]
    fn a_full_battery_does_not_charge() {
        assert_eq!([power(false, 100), power(true, 99), power(true, 100)], [Power::OnBattery, Power::Charging, Power::Full]);
    }
}
