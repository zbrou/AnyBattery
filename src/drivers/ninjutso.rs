//! Ninjutso Sora V2, Sora V3 and Ten, and the Sprime PM1.
//!
//! There are two ways of asking, both in a feature report that later has the answer:
//!
//! - Sora V2 and PM1: `05 15 00 00 01` gives in bytes 9 to 12 the percentage, whether it charges,
//!   whether it is full and whether the mouse is there. On the cable it says that it is not there.
//!   A Sora V2 with a zero is full.
//! - Ten and Sora V3: `06 CC 00 00 01` gives one value in byte 8. CC is 0x13 for whether the mouse
//!   is there, 0x12 for the percentage and 0x11 for whether it charges.
//!
//! The first Sora, with 4K, is in [`super::compx`].
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`ninjutso.cpp`, `sprime.cpp`), its
//! [version in Rust](https://github.com/ferloom/Wireless-Device-Battery-Monitor) (`ninjutso.rs`),
//! [ninjutso-battery-tray](https://github.com/DrStopor/ninjutso-battery-tray) and
//! [HaloBattery](https://github.com/HeyOkay/HaloBattery) (issue 462).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "ninjutso", supports: |d| mice::known(MICE, d).is_some() && d.has(control), read };

const NORDIC: u16 = 0x1915;
const SPRIME: &str = "Sprime PM1";
const TEN: &str = "Ninjutso Ten";

#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x1915_ae1c, 0x1915_ae11, "Ninjutso Sora V2"),
    mouse(0x1915_ae8c, 0,           "Ninjutso Sora V2 8K"),
    mouse(0x1915_ac1c, 0x1915_ac11, SPRIME),
    mouse(0x1915_ac1c, 0x1915_ac12, SPRIME),
    mouse(0x1915_ac1c, 0x1915_ac13, SPRIME),
    mouse(0x1915_ad8c, 0,           SPRIME),
    mouse(0x093a_eb01, 0x093a_e020, TEN),
    mouse(0x093a_eb02, 0x093a_e010, "Ninjutso Sora V3"),
];

/// Both ways have a collection that only takes feature reports.
fn control(c: &Collection) -> bool {
    match (c.caps.page, c.caps.usage) {
        (0xffa0, 0x0001) => c.caps.input == 0 && c.caps.feature >= 32,
        (0xff01, 0x0001) => c.caps.feature == 16,
        _ => false,
    }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(reading) = mice::known(MICE, device) else { return Vec::new() };
    let (wired, name) = (reading.wired, reading.name.clone());
    mice::ask(device, reading, Access::Features, control, |port| match device.vendor {
        NORDIC => status(port, wired, name != SPRIME).or_else(|| status(port, wired, name != SPRIME)),
        // Nobody has seen a Sora V3 answer if it is there.
        _ if name == TEN && value(port, 0x13)? != 1 => None,
        _ => {
            let level = value(port, 0x12).filter(|level| (1..=100).contains(level))?;
            Some((level, mice::power(value(port, 0x11)? != 0, level)))
        }
    })
}

/// A mouse that wakes up says first that it is not there.
fn status(port: &mut dyn Port, wired: bool, zero_is_full: bool) -> Option<(u8, Power)> {
    let mut request = [0u8; 32];
    request[..5].copy_from_slice(&[0x05, 0x15, 0, 0, 1]);
    if !port.set_feature(&request) {
        return None;
    }
    (0..3).find_map(|_| {
        port.pause(Duration::from_millis(60));
        match port.get_short_feature(0x05, 32)?.as_slice() {
            // The question has zeros in all of it, so on the cable it needs something else.
            [0x05, 0x15, _, _, _, _, _, _, _, 0, 0, 0, 0, ..] => None,
            [0x05, 0x15, _, _, _, _, _, _, _, level @ 0..=100, charging, full, there, ..] if *there != 0 || wired => {
                let level = if *full != 0 || *level == 0 && zero_is_full { 100 } else { *level };
                Some((level, mice::power(*charging != 0 || *full != 0 || wired, level)))
            }
            _ => None,
        }
    })
}

fn value(port: &mut dyn Port, command: u8) -> Option<u8> {
    let mut request = [0u8; 16];
    request[..5].copy_from_slice(&[0x06, command, 0, 0, 1]);
    hid::ask_by_feature(port, &request, Duration::from_millis(40), 3, |r| match r {
        [0x06, c, _, _, _, _, _, _, value, ..] if *c == command => Some(*value),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{Caps, fake, fake::Step::*};

    const NORDIC_CAPS: Caps = Caps { page: 0xffa0, usage: 0x0001, input: 0, output: 0, feature: 74 };
    const PIXART_CAPS: Caps = Caps { page: 0xff01, usage: 0x0001, input: 0, output: 0, feature: 16 };

    fn read_one(vendor: u16, product: u16, caps: Caps, steps: &[fake::Step]) -> Reading {
        let device = fake::device(vendor, product, caps, steps);
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// The second one is what an owner of a Sora V2 8K saw when NinjaForce said 16 %.
    #[test]
    fn sora_v2() {
        let ask = SetFeature(hex("05 15 00 00 01"));
        let answer = |rest: &str| Feature(hex(&format!("05 15 00 00 01 00 00 00 00 {rest}")));
        let steps = [ask.clone(), answer("00 00 00 00"), answer("4b 00 00 00"), answer("4b 00 00 01")];
        assert_eq!(read_one(0x1915, 0xae1c, NORDIC_CAPS, &steps).level, Some(75));
        assert_eq!(read_one(0x1915, 0xae8c, NORDIC_CAPS, &[ask.clone(), answer("0f 00 00 01")]).level, Some(15));
        let full = read_one(0x1915, 0xae1c, NORDIC_CAPS, &[ask.clone(), answer("00 00 00 01")]);
        assert_eq!((full.level, full.power), (Some(100), Power::OnBattery));
        let cable = read_one(0x1915, 0xae11, NORDIC_CAPS, &[ask.clone(), answer("4b 00 00 00")]);
        assert_eq!((cable.level, cable.power, cable.id.as_str()), (Some(75), Power::Charging, "1915:ae1c"));
        let pm1 = read_one(0x1915, 0xac12, NORDIC_CAPS, &[ask.clone(), answer("63 00 01 00")]);
        assert_eq!((pm1.level, pm1.power, pm1.name.as_str()), (Some(100), Power::Full, SPRIME));
        // Off: it never says that the mouse is there.
        let away = answer("4b 00 00 00");
        let steps = [ask.clone(), away.clone(), away.clone(), away.clone(), ask, away.clone(), away.clone(), away];
        assert_eq!(read_one(0x1915, 0xac1c, NORDIC_CAPS, &steps).level, None);
    }

    #[test]
    fn ten_and_sora_v3() {
        let ask = |command: &str| SetFeature(hex(&format!("06 {command} 00 00 01")));
        let answer = |command: &str, value: &str| Feature(hex(&format!("06 {command} 00 00 01 00 01 00 {value}")));
        let steps =
            [ask("13"), answer("11", "00"), answer("13", "01"), ask("12"), answer("12", "47"), ask("11"), answer("11", "01")];
        let ten = read_one(0x093a, 0xeb01, PIXART_CAPS, &steps);
        assert_eq!((ten.level, ten.power, ten.name.as_str()), (Some(71), Power::Charging, TEN));
        assert_eq!(read_one(0x093a, 0xe020, PIXART_CAPS, &[ask("13"), answer("13", "00")]).level, None);
        let steps = [ask("12"), answer("12", "2a"), ask("11"), answer("11", "00")];
        assert_eq!(read_one(0x093a, 0xeb02, PIXART_CAPS, &steps).level, Some(42));
        assert_eq!(read_one(0x093a, 0xeb02, PIXART_CAPS, &[ask("12"), Silence, Silence, Silence]).level, None);
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |vendor, product, caps| (DRIVER.supports)(&fake::device(vendor, product, caps, &[]));
        // The loader of the PM1 shows the same collection.
        assert!(!supports(0x1915, 0xac0b, NORDIC_CAPS) && !supports(0x093a, 0x821d, PIXART_CAPS));
        assert!(!supports(0x1915, 0xae1c, Caps { input: 9, feature: 0, ..NORDIC_CAPS }));
    }
}
