//! Mice with the ready-made receiver of Sinowealth: Redragon M690 PRO, M602-KS, M910-KS and
//! M811 PRO, Lenovo Legion M5, M7 and M500 and others.
//!
//! A feature report of 8 bytes with number 5 carries the questions and the answers:
//!
//! ```text
//! 05 80  ->  05 80 01 ..   the mouse is there; with a zero it is off
//! 05 90  ->  05 90 11 LL   LL is the percentage, by the receiver
//!            05 90 10 ST   ST is 1 while it charges and 2 when it is full, by the cable
//! ```
//!
//! The receiver repeats the last level of a mouse that is off, so it is asked for the mouse first.
//! On the cable nobody knows the level until it is full.
//!
//! Sources: [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol)
//! (`docs/redragon-m690-pro-testing.md`, `captures/redragon-m690-pro`) and
//! [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`sinowealth_receiver.cpp`, `known_receivers.cpp`).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Caps, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "sinowealth", supports: |d| mice::known(MICE, d).is_some() && d.has(control), read };

const REPORT: u8 = 0x05;
const LINK: u8 = 0x80;
const POWER: u8 = 0x90;

#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x258a_002f, 0x258a_002e, ""), // most of them say nothing about themselves
    mouse(0x258a_009a, 0,           "Lenovo Legion M500"),
    mouse(0x17ef_617e, 0,           "Lenovo Legion M5"),
    mouse(0x17ef_618b, 0,           "Lenovo Legion M5 Pro"),
    mouse(0x17ef_6166, 0,           "Lenovo Legion M7"),
    mouse(0x145f_0320, 0,           "Trust REDEX V2"),
];

fn control(c: &Collection) -> bool {
    c.caps == Caps { page: 0xff00, usage: 0x0001, input: 0, output: 0, feature: 8 }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(mut reading) = mice::known(MICE, device) else { return Vec::new() };
    let label = device.label.trim();
    if ["M690", "M602", "M910", "M811"].iter().any(|model| label.starts_with(model)) {
        reading.name = format!("Redragon {}", label.replace("-PRO", " PRO"));
    }
    let Some(mut port) = device.open(Access::Features, control) else { return vec![reading] };
    if !reading.wired && ask(&mut *port, LINK).is_none_or(|[there, _]| there != 1) {
        return vec![reading];
    }
    vec![match ask(&mut *port, POWER) {
        Some([0x11, level @ 0..=100]) => reading.level(level),
        Some([0x10, 1]) => reading.power(Power::Charging),
        Some([0x10, 2]) => reading.level(100).power(Power::Full),
        _ => reading,
    }]
}

fn ask(port: &mut dyn Port, command: u8) -> Option<[u8; 2]> {
    hid::ask_by_feature(port, &[REPORT, command], Duration::from_millis(100), 2, |r| match r {
        // Two zeros are still our question.
        [REPORT, c, a, b, ..] if *c == command && (*a, *b) != (0, 0) => Some([*a, *b]),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};

    const CONTROL: Caps = Caps { page: 0xff00, usage: 0x0001, input: 0, output: 0, feature: 8 };

    fn read_one(product: u16, label: &str, steps: &[fake::Step]) -> Reading {
        let device = HidDevice { label: label.into(), ..fake::device(0x258a, product, CONTROL, steps) };
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// What a Redragon M690 PRO answered to the program of Redragon.
    #[test]
    fn reads_a_real_mouse() {
        let link = SetFeature(hex("05 80"));
        let power = SetFeature(hex("05 90"));
        let steps =
            [link.clone(), Feature(hex("05 80 01 01")), power.clone(), Feature(hex("05 90")), Feature(hex("05 90 11 63"))];
        let reading = read_one(0x002f, "M690-PRO", &steps);
        assert_eq!((reading.level, reading.name.as_str()), (Some(99), "Redragon M690 PRO"));
        // Asleep: the receiver would say 100.
        let reading = read_one(0x002f, "2.4G Wireless Receiver", &[link.clone(), Feature(hex("05 80 00 02"))]);
        assert_eq!((reading.level, reading.name.as_str()), (None, "Wireless mouse"));
        assert_eq!(read_one(0x002f, "", &[link.clone(), Silence, Silence]).level, None);
        // The answer to another program, and an impossible one.
        let steps = [link, Feature(hex("05 80 01 01")), power, Feature(hex("05 80 01 01")), Feature(hex("05 90 11 c8"))];
        assert_eq!(read_one(0x002f, "", &steps).level, None);
    }

    #[test]
    fn on_the_cable_it_only_knows_when_it_is_full() {
        let power = SetFeature(hex("05 90"));
        let charging = read_one(0x002e, "", &[power.clone(), Feature(hex("05 90 10 01"))]);
        assert_eq!(
            (charging.level, charging.power, charging.wired, charging.id.as_str()),
            (None, Power::Charging, true, "258a:002f")
        );
        let full = read_one(0x002e, "", &[power, Feature(hex("05 90 10 02"))]);
        assert_eq!((full.level, full.power), (Some(100), Power::Full));
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |vendor, product, caps| (DRIVER.supports)(&fake::device(vendor, product, caps, &[]));
        // The keyboards of this factory have a longer report in the same place.
        assert!(!supports(0x258a, 0x010c, CONTROL) && !supports(0x258a, 0x002f, Caps { feature: 520, ..CONTROL }));
        assert!(!supports(0x258a, 0x002f, Caps { input: 8, ..CONTROL }));
    }
}
