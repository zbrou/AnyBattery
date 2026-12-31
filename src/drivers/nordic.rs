//! Mice on Nordic electronics that use the frames of the Keychron Launcher: Darmoshark M3S Pro and
//! M3 PRO, WAIZOWL OGM, Orbital Pathfinder and others. All have the vendor number of Nordic (1915).
//!
//! The frames are 64 bytes without a report number, in a collection that only does this:
//!
//! ```text
//! question  WW 00 81 01 .. SS                WW 41 by the receiver, 01 by the cable
//! answer    WW 00 8C 01 00 ST PP .. SS       ST 0 on battery, 2 full, others charging   PP percentage
//! ```
//!
//! SS makes the 64 bytes add up to 0xA1. The answer of the cable does not always have it. Some
//! models put 8E where others put 8C. A level of zero is a receiver that lost its mouse.
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`darmoshark.cpp`, `known_receivers.cpp`, `autodetect.cpp`, issue 4422) and its
//! [version in Rust](https://github.com/ferloom/Wireless-Device-Battery-Monitor)
//! (`darmoshark_m3pro.rs`, `waizowl_ogm.rs`), with captures of each of the three brands.

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Caps, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver =
    Driver { name: "nordic", supports: |d| d.vendor == VENDOR && d.has(control) && mice::is_mouse(d), read };

const VENDOR: u16 = 0x1915;

#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x1915_0723, 0,           "Darmoshark M3S Pro"),
    mouse(0x1915_0725, 0x1915_072d, "Darmoshark M3 PRO"),
    mouse(0x1915_0734, 0x1915_072d, "Darmoshark M3 PRO"),
    mouse(0x1915_073a, 0,           "Darmoshark M3 PRO MAX"),
    mouse(0x1915_073e, 0,           "Darmoshark M3 Micro Pro"),
    mouse(0x1915_0809, 0,           "Darmoshark M3 Micro V2"),
    mouse(0x1915_0805, 0,           "Darmoshark M3 ULTRA"),
    mouse(0x1915_0728, 0x1915_07a0, "WAIZOWL OGM"),
    mouse(0x1915_0727, 0,           "WAIZOWL OGM Wireless"),
    mouse(0,           0x1915_07a3, "WAIZOWL OGM Cloud XS"),
    mouse(0x1915_0746, 0x1915_0747, "Orbital Pathfinder"),
    mouse(0x1915_080c, 0,           "Orbital Pathfinder 1A"),
    mouse(0x1915_0724, 0,           "Lethal Gaming Gear LA-1"),
];

/// Windows gives the page and the usage of the Orbital the other way round.
fn control(c: &Collection) -> bool {
    let right = Caps { page: 0xff0a, usage: 0x0001, input: 65, output: 65, feature: 0 };
    c.caps == right || c.caps == Caps { page: right.usage, usage: right.page, ..right }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let reading = mice::known(MICE, device).unwrap_or_else(|| mice::unknown(device, ""));
    let way = if reading.wired { 0x01 } else { 0x41 };
    mice::ask(device, reading, Access::Talk, control, |port| battery(port, way).or_else(|| battery(port, way)))
}

fn sum(frame: &[u8]) -> u8 {
    frame.iter().fold(0, |sum, byte| sum.wrapping_add(*byte))
}

fn battery(port: &mut dyn Port, way: u8) -> Option<(u8, Power)> {
    let mut request = [0u8; 65];
    request[1..5].copy_from_slice(&[way, 0x00, 0x81, 0x01]);
    request[64] = 0xa1u8.wrapping_sub(sum(&request));
    hid::ask(port, &request, Duration::from_millis(500), |r| match r {
        [_, w, 0x00, 0x8c | 0x8e, 0x01, _, state, level @ 1..=100, ..] if *w == way && (way == 0x01 || sum(r) == 0xa1) => {
            Some((*level, if *state == 2 { Power::Full } else { mice::power(*state != 0, *level) }))
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};

    const CONTROL: Caps = Caps { page: 0xff0a, usage: 0x0001, input: 65, output: 65, feature: 0 };
    const POINTER: Caps = Caps { page: 0x0001, usage: 0x0002, input: 8, output: 0, feature: 0 };

    /// A frame with what it starts with and its last byte.
    fn frame(start: &str, last: u8) -> Vec<u8> {
        let mut frame = hex(start);
        frame.resize(65, 0);
        frame[64] = last;
        frame
    }

    fn read_one(product: u16, caps: Caps, steps: &[fake::Step]) -> Reading {
        let device = fake::device_with(VENDOR, product, &[POINTER, caps], steps);
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// Orbital Pathfinder by its receiver and on its cable, and WAIZOWL OGM on its cable.
    #[test]
    fn reads_real_mice() {
        let by_air = Write(frame("00 41 00 81 01", 0xde));
        let by_cable = Write(frame("00 01 00 81 01", 0x1e));
        let odd = Caps { page: 0x0001, usage: 0xff0a, ..CONTROL };
        let answer = frame("00 41 00 8e 01 00 00 3f 00 00 03 06 00 00 00 ff 08 07 00", 0x7b);
        let reading = read_one(0x0746, odd, &[by_air, Input(answer)]);
        assert_eq!((reading.level, reading.power), (Some(63), Power::OnBattery));
        let answer = frame("00 01 00 8e 01 00 01 42 00 00 03 03 00 00 00 ff 08 07 00", 0xba);
        let reading = read_one(0x0747, odd, &[by_cable.clone(), Input(answer)]);
        assert_eq!((reading.level, reading.power, reading.id.as_str()), (Some(66), Power::Charging, "1915:0746"));
        let answer = frame("00 01 00 8c 01 00 01 64 00 00 03 03", 0);
        assert_eq!(read_one(0x07a0, CONTROL, &[by_cable, Input(answer)]).power, Power::Full);
    }

    #[test]
    fn wrong_answers_are_ignored() {
        let ask = Write(frame("00 41 00 81 01", 0xde));
        let steps = [
            ask.clone(),
            Input(frame("00 41 00 81 01", 0xde)),          // our own question
            Input(frame("00 1f 00 81 01", 0x00)),          // it did not understand
            Input(frame("00 41 00 8c 01 00 00 5c", 0x00)), // it does not add up
            Input(frame("00 01 00 8c 01 00 00 5c", 0xb7)), // the cable of another mouse
            Input(frame("00 41 00 8c 01 00 00 00", 0xd3)), // nobody behind
            Input(frame("00 41 00 8c 01 00 00 5c", 0x77)),
        ];
        assert_eq!(read_one(0x0725, CONTROL, &steps).level, Some(92));
        assert_eq!(read_one(0x0725, CONTROL, &[ask.clone(), Silence, ask, Silence]).level, None);
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |vendor, all: &[Caps]| (DRIVER.supports)(&fake::device_with(vendor, 0x0801, all, &[]));
        assert!(supports(VENDOR, &[POINTER, CONTROL]));
        // Keychron has the same collection, but its own module; a loader has no pointer.
        assert!(!supports(0x3434, &[POINTER, CONTROL]) && !supports(VENDOR, &[CONTROL]));
        assert!(!supports(VENDOR, &[POINTER, Caps { input: 33, output: 33, ..CONTROL }]));
    }
}
