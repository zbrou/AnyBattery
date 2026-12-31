//! VAXEE and ZYGEN mice, and the eS mice that VAXEE makes for Pulsar.
//!
//! Feature report 14 reads one value at a time. The answer takes its place some tenths of a second
//! later:
//!
//! ```text
//! 0E A5 CC 01 01  ->  0E A5 CC .. 01 VV     CC 0B level, from 0 to 20   CC 10 1 when it charges
//! ```
//!
//! A two where the first 01 is would write the value, so that byte never changes here.
//!
//! Sources: [mouse-battery-monitor](https://github.com/stuffz/mouse-battery-monitor)
//! (`docs/VAXEE.md`), [HaloBattery](https://github.com/HeyOkay/HaloBattery) (`docs/protocols.md`,
//! issue 794), [mousebatt](https://github.com/ryanlewis/mousebatt) (`src/protocol.rs`) and
//! [BatteryTray](https://github.com/qu1ncky/BatteryTray) (`mice_brands.rs`).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver {
    name: "vaxee",
    supports: |d| (d.vendor == VAXEE && d.bus == Bus::Usb || mice::known(MICE, d).is_some()) && d.has(control),
    read,
};

const VAXEE: u16 = 0x3057;
const LEVEL: u8 = 0x0b;
const CHARGING: u8 = 0x10;

const MICE: &[Mouse] =
    &[mouse(0x3710_5602, 0x3710_9604, "Pulsar eS wireless mouse"), mouse(0x3710_5602, 0x3710_9605, "Pulsar eS wireless mouse")];

/// The rest of VAXEE are mice on their cable.
const RECEIVERS: &[u16] = &[0x0005, 0x1001, 0x1002, 0x2001, 0x2002];

fn control(c: &Collection) -> bool {
    (c.caps.page, c.caps.usage, c.caps.feature) == (0xff05, 0x0001, 64)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    // Its receivers do not say which mouse they have, so all of them are the same one.
    let reading = mice::known(MICE, device).unwrap_or_else(|| {
        let wired = !RECEIVERS.contains(&device.product);
        let name = if wired { mice::called(device, "VAXEE") } else { "VAXEE wireless mouse".into() };
        Reading::new(super::id_of(VAXEE, RECEIVERS[0]), name, Kind::Mouse).wired(wired)
    });
    mice::ask(device, reading, Access::Features, control, |port| {
        // Zero is what the question itself has there.
        let level = ask(port, LEVEL, |value| (1..=20).contains(&value))? * 5;
        let charging = ask(port, CHARGING, |_| true) == Some(1);
        Some((level, mice::power(charging, level)))
    })
}

fn ask(port: &mut dyn Port, value: u8, good: fn(u8) -> bool) -> Option<u8> {
    const READ: u8 = 1;
    const WAITING: u8 = 3;
    hid::ask_by_feature(port, &[0x0e, 0xa5, value, READ, 1], Duration::from_millis(100), 4, |r| match r {
        [0x0e, 0xa5, v, state, 1, answer, ..] if *v == value && *state != WAITING && good(*answer) => Some(*answer),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{Caps, fake, fake::Step::*};
    use crate::model::Power;

    const CONTROL: Caps = Caps { page: 0xff05, usage: 0x0001, input: 0, output: 0, feature: 64 };

    fn read_one(vendor: u16, product: u16, steps: &[fake::Step]) -> Reading {
        let device = fake::device(vendor, product, CONTROL, steps);
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    #[test]
    fn reads_in_steps_of_five() {
        let steps = [
            SetFeature(hex("0e a5 0b 01 01")),
            Feature(hex("0e a5 0b 01 01 00")), // still the question
            Feature(hex("0e a5 10 01 01 01")), // what somebody asked before
            Feature(hex("0e a5 0b 01 01 0e")),
            SetFeature(hex("0e a5 10 01 01")),
            Feature(hex("0e a5 10 01 01 00")),
        ];
        let reading = read_one(0x3057, 0x2001, &steps);
        assert_eq!((reading.level, reading.power, reading.id.as_str()), (Some(70), Power::OnBattery, "3057:0005"));
        let steps = [
            SetFeature(hex("0e a5 0b 01 01")),
            Feature(hex("0e a5 0b 03 01 14")), // not ready
            Feature(hex("0e a5 0b 01 01 14")),
            SetFeature(hex("0e a5 10 01 01")),
            Feature(hex("0e a5 10 01 01 01")),
        ];
        let reading = read_one(0x3710, 0x9604, &steps);
        assert_eq!(
            (reading.level, reading.power, reading.wired, reading.id.as_str()),
            (Some(100), Power::Full, true, "3710:5602")
        );
    }

    #[test]
    fn a_mouse_that_is_off_has_no_level() {
        let ask = SetFeature(hex("0e a5 0b 01 01"));
        assert_eq!(read_one(0x3057, 0x1011, &[ask.clone(), Silence, Silence, Silence, Silence]).level, None);
        let busy = Feature(hex("0e a5 0b 01 01 ff"));
        assert_eq!(read_one(0x3710, 0x5602, &[ask, busy.clone(), busy.clone(), busy.clone(), busy]).level, None);
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |vendor, product, caps| (DRIVER.supports)(&fake::device(vendor, product, caps, &[]));
        assert!(!supports(0x3710, 0x5406, CONTROL) && !supports(0x373b, 0x1216, CONTROL));
        assert!(!supports(0x3057, 0x2001, Caps { feature: 65, ..CONTROL }));
    }
}
