//! ROYUAN receivers: the 2.4 GHz keyboards of Akko, MonsGeek, Epomaker, AJAZZ, Attack Shark, VGN,
//! Valkyrie and CHERRY that are made on that platform.
//!
//! The receiver remembers the last level that the keyboard told it, and answers by itself. The
//! question never reaches the keyboard, so it does not wake it up.
//!
//! - Question: feature report 0 with the command F7 and its checksum in byte 8.
//! - Answer: [2] level of the keyboard, [3] level of a mouse on the same receiver, [4] and [5]
//!   whether each one is away (0 is connected), [6] ready for more, [7] what is paired: 1 a
//!   keyboard, 2 a mouse, 3 both. All zeros from [2] to [6] is "not yet".
//!
//! Nothing says whether it is charging. With the cable in, the level is 20 to 30 points too high.
//!
//! Wired keyboards of the same platform have the same collection and other questions, so only
//! receivers are read. Those of mice are not in this list either.
//!
//! Sources: dniminenn/sharkfin (docs/PROTOCOL.md, measured), echtzeit-solutions/monsgeek-akko-linux
//! (docs/PROTOCOL.md §2), qu1ncky/BatteryTray (providers/rongyuan.rs), krisgfx9 and ferloom
//! Wireless-Device-Battery-Monitor (drivers/rongyuan), and VGN's own table of receivers.
//! Some projects take byte 4 for "charging": the makers' own programs and the captures of a
//! keyboard that sleeps say that it is the connection.

use super::polite::ANY;
use super::{Driver, id, slot_id};
use crate::hid::{Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "royuan", supports, read };

const ROYUAN: u16 = 0x3151;

/// Receivers of keyboards. Without a name, several brands use the same number. The last thing is
/// whether somebody has read one; the others are in the lists of their makers.
const RECEIVERS: &[(u16, u16, &str, bool)] = &[
    (ROYUAN, 0x4011, "", true), // Epomaker TH80, AJAZZ AK870, Akko 5075B Plus, MonsGeek M5W, Attack Shark K86
    (ROYUAN, 0x5006, "", true), // Attack Shark X820 Ultra, Akko Air 01
    (ROYUAN, 0x5026, "", true), // MonsGeek FUN60 Pro, Attack Shark X82 Pro HE
    (ROYUAN, 0x5038, "", true), // MonsGeek M1 V5 TMR, Epomaker G84 HE, VGN Neon75
    (ROYUAN, 0x5055, "VGN Neon75 Extreme", false),
    (0x046a, 0x012f, "CHERRY MX 8.2 TMR", true),
    (0x374a, 0xa272, "Valkyrie VK87 Max V2", false),
    (0x391d, 0x2a05, "VGN Neon75 Air", false),
    (0x391d, 0x2a07, "VGN Neon75 Turbo", false),
];

/// Name, if it has one, and whether somebody has read one.
fn listed(device: &HidDevice) -> Option<(&'static str, bool)> {
    RECEIVERS.iter().find(|r| device.is(r.0, r.1)).map(|r| (r.2, r.3))
}

/// "2.4G Wireless Keyboard", with or without a brand. The wired ones do not say 2.4G.
fn says_wireless_keyboard(label: &str) -> bool {
    label.contains("2.4G") && label.contains("Keyboard")
}

fn status(c: &Collection) -> bool {
    c.caps.page == 0xffff && c.caps.usage == 2 && (c.caps.input, c.caps.output, c.caps.feature) == (0, 0, 65)
}

fn supports(device: &HidDevice) -> bool {
    let known = listed(device).is_some() || device.vendor == ROYUAN && says_wireless_keyboard(&device.label);
    known && device.bus == Bus::Usb && device.has(status)
}

/// What the receiver calls itself, without the platform: "ROYUAN Akko 2.4G Wireless Keyboard" is an Akko.
fn name(device: &HidDevice) -> String {
    if let Some((name, _)) = listed(device).filter(|(name, _)| !name.is_empty()) {
        return name.into();
    }
    let words: Vec<&str> = device.label.split_whitespace().filter(|w| !["ROYUAN", "2.4G"].contains(w)).collect();
    if words.is_empty() { ANY.into() } else { words.join(" ") }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let mut keyboard = Reading::new(id(device), name(device), Kind::Keyboard);
    if !listed(device).is_some_and(|(_, measured)| measured) {
        keyboard = keyboard.unsure();
    }
    let Some(answer) = device.open(Access::Features, status).and_then(|mut port| ask(&mut *port)) else { return vec![keyboard] };
    if let Some(level) = answer.keyboard {
        keyboard = keyboard.level(level);
    }
    let mut readings = vec![keyboard];
    if let Some(level) = answer.mouse {
        readings.push(Reading::new(slot_id(device, "mouse"), "Wireless Mouse", Kind::Mouse).level(level));
    }
    readings
}

struct Levels {
    keyboard: Option<u8>,
    mouse: Option<u8>,
}

fn ask(port: &mut dyn Port) -> Option<Levels> {
    for _ in 0..3 {
        if !port.set_feature(&[0, 0xf7, 0, 0, 0, 0, 0, 0, 0x08]) {
            return None;
        }
        port.pause(Duration::from_millis(20));
        let answer = port.get_feature(0)?;
        // The answer does not repeat the question, so everything in it has to make sense.
        if let [0, _, keys @ ..=100, mouse @ ..=100, no_keys @ ..=1, no_mouse @ ..=1, ready @ ..=1, paired @ 1..=3, ..] =
            answer[..]
            && [keys, mouse, no_keys, no_mouse, ready] != [0; 5]
        {
            let level = |level: u8, away: u8, bit: u8| (level > 0 && away == 0 && paired & bit != 0).then_some(level);
            return Some(Levels { keyboard: level(keys, no_keys, 1), mouse: level(mouse, no_mouse, 2) });
        }
        port.pause(Duration::from_millis(100));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*};
    use crate::model::Power;

    const CAPS: Caps = Caps { page: 0xffff, usage: 2, input: 0, output: 0, feature: 65 };

    fn question() -> Step {
        SetFeature(vec![0, 0xf7, 0, 0, 0, 0, 0, 0, 0x08])
    }

    fn receiver(product: u16, label: &str, answers: &[&[u8]]) -> HidDevice {
        let steps: Vec<Step> = answers.iter().flat_map(|a| [question(), Feature(a.to_vec())]).collect();
        let mut device = fake::device(ROYUAN, product, CAPS, &steps);
        device.label = label.into();
        device
    }

    /// What real receivers said.
    #[test]
    fn reads_real_receivers() {
        for (answer, level) in [
            ([0, 0x01, 0x60, 0x00, 0, 1, 1, 1, 0x00], Some(96)),  // sharkfin
            ([0, 0x00, 0x29, 0x00, 0, 1, 1, 1, 0x60], Some(41)),  // AJAZZ AK870 (vigil-watt)
            ([0, 0x00, 0x1c, 0x64, 0, 1, 1, 1, 0x00], Some(28)),  // Attack Shark X82 Pro HE (BatteryTray#5)
            ([0, 0x00, 0x64, 0x00, 0, 1, 1, 1, 0x00], Some(100)), // Attack Shark X820 Ultra (HaloBattery#372)
            ([0, 0x01, 0x4d, 0x00, 0, 0, 0, 1, 0x00], Some(77)),  // no mouse, although it says 0 (HaloBattery)
            // Asleep: the level is an old one.
            ([0, 0x00, 0x34, 0x00, 1, 1, 1, 1, 0x00], None), // BatteryHub, docs/royuan_2.4g_keyboard.md
            ([0, 0x00, 0x35, 0x00, 1, 1, 1, 1, 0x00], None), // CHERRY MX 8.2 TMR (ferloom#1350)
        ] {
            let device = receiver(0x4011, "2.4G Wireless Keyboard", &[&answer]);
            let readings = read(&device);
            assert_eq!(readings.len(), 1, "{answer:02x?}");
            assert_eq!((readings[0].level, readings[0].power), (level, Power::OnBattery), "{answer:02x?}");
            assert_eq!(readings[0].name, "Wireless Keyboard");
        }
    }

    #[test]
    fn waits_until_the_receiver_is_ready() {
        let device = receiver(0x5038, "", &[&[0, 1, 0, 0, 0, 0, 0, 1], &[0, 1, 77, 0, 0, 1, 1, 1]]);
        assert_eq!(read(&device)[0].level, Some(77));
        let device = receiver(0x5038, "", &[&[0; 8], &[0; 8], &[0; 8]]);
        assert_eq!(read(&device)[0].level, None);
        assert_eq!(device.fake.unwrap().left(), 0);
    }

    #[test]
    fn a_mouse_on_the_same_receiver_is_another_device() {
        let device = receiver(0x4011, "ROYUAN MonsGeek 2.4G Wireless Keyboard", &[&[0, 0, 80, 55, 0, 0, 1, 3]]);
        let readings = read(&device);
        assert_eq!((&*readings[0].name, readings[0].level), ("MonsGeek Wireless Keyboard", Some(80)));
        assert_eq!((readings[1].kind, readings[1].level), (Kind::Mouse, Some(55)));
        assert_ne!(readings[0].id, readings[1].id);
        // Not paired, even if it has a level.
        assert_eq!(read(&receiver(0x4011, "", &[&[0, 1, 80, 55, 0, 0, 1, 1]])).len(), 1);
    }

    #[test]
    fn answers_to_other_programs_are_not_levels() {
        for answer in [
            [0, 0x8f, 0x90, 0x02, 0x24, 0, 1, 1],
            [0, 1, 50, 0, 0, 0, 1, 0],
            [0, 1, 50, 0, 7, 0, 1, 1],
            [5, 1, 50, 0, 0, 0, 1, 1],
        ] {
            assert_eq!(read(&receiver(0x4011, "", &[&answer[..]; 3]))[0].level, None, "{answer:02x?}");
            assert_eq!(read(&receiver(0x4011, "", &[&answer, &[0, 0, 50, 0, 0, 1, 1, 1]]))[0].level, Some(50));
        }
        let silent = fake::device(ROYUAN, 0x4011, CAPS, &[question(), Silence]);
        assert_eq!(read(&silent)[0].level, None);
    }

    #[test]
    fn only_receivers_of_keyboards() {
        for (vendor, product, ..) in RECEIVERS {
            assert!(supports(&fake::device(*vendor, *product, CAPS, &[])));
            assert_eq!(RECEIVERS.iter().filter(|r| (r.0, r.1) == (*vendor, *product)).count(), 1);
        }
        // A receiver that is in no list but says what it is.
        let device = receiver(0x5999, "Akko 2.4G Wireless Keyboard", &[&[0, 0, 50, 0, 0, 1, 1, 1]]);
        assert!(supports(&device));
        let reading = &read(&device)[0];
        assert_eq!((&*reading.name, reading.level, reading.certain), ("Akko Wireless Keyboard", Some(50), false));
        // Wired keyboards, mice, bluetooth and other collections.
        assert!(!supports(&receiver(0x5030, "Gaming Keyboard", &[])));
        assert!(!supports(&receiver(0x4015, "MonsGeek Keyboard", &[])));
        assert!(!supports(&receiver(0x402d, "2.4G Wireless Mouse", &[])));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..receiver(0x4011, "", &[]) }));
        assert!(!supports(&fake::device(ROYUAN, 0x4011, Caps { feature: 64, ..CAPS }, &[])));
        assert!(!supports(&fake::device(0x320f, 0x504a, CAPS, &[])));
    }
}
