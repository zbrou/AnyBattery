//! Pulsar mice that are not CompX inside: X2 V3, X2A V3, X3, Xlite V4 and Feinmann F01 (Sonix), and
//! the ZYWOO. The other Pulsar mice are in [`super::compx`], and the eS ones in [`super::vaxee`].
//!
//! The Sonix ones have a feature report of 64 bytes without number for questions and answers:
//!
//! ```text
//! 00 00 08 81 01 .. 8A 00  ->  00 ST 08 81 01 .. .. PP     the last two bytes add up the rest
//! ```
//!
//! ST is 1 when the answer is there, 2 while the receiver waits for the mouse and 5 when it is
//! asleep. The receiver of 1000 Hz gets lost when it is asked again before it has finished, and then
//! only unplugging it helps. So nothing is sent while there is a 2, and nothing is sent twice. That
//! receiver also says if the mouse is charging (`08 83 01`) and which mouse it is (`01 84 04`).
//!
//! The ZYWOO answers `B4` with its level, in another collection.
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`pulsar.cpp`, issues 54, 911 and 3753),
//! [PulsarBattery](https://github.com/darthsoup/PulsarBattery) (`Sonix64Protocol.cs`) and
//! [pulsar-mouse-linux](https://github.com/bluesceada/pulsar-mouse-linux).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Bus, Caps, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver {
    name: "pulsar",
    supports: |d| (mice::known(MICE, d).is_some() || is_shared(d)) && (d.has(sonix) || d.has(zywoo)),
    read,
};

const PULSAR: u16 = 0x3710;
/// Receivers of several mice, of 1000 and 8000 Hz.
const RECEIVER_1K: u16 = 0x5402;
const RECEIVER_8K: u16 = 0x5403;

#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x3710_5404, 0,           "Pulsar Feinmann F01"),
    mouse(0x3710_5405, 0x3710_7401, "Pulsar ZYWOO The Chosen X"),
    mouse(0,           0x3710_3401, "Pulsar Xlite V4"),
    mouse(0,           0x3710_3402, "Pulsar X2 V3"),
    mouse(0,           0x3710_3404, "Pulsar X2A V3"),
    mouse(0,           0x3710_3406, "Pulsar X2 V3 eS"),
    mouse(0,           0x3710_3409, "Pulsar X3"),
];

const LEVEL: [u8; 3] = [0x08, 0x81, 0x01];
const CHARGING: [u8; 3] = [0x08, 0x83, 0x01];
const WHOSE: [u8; 3] = [0x01, 0x84, 0x04];

fn is_shared(device: &HidDevice) -> bool {
    device.vendor == PULSAR && device.bus == Bus::Usb && [RECEIVER_1K, RECEIVER_8K].contains(&device.product)
}

/// Interface 2 has the same collection, but it takes no questions.
fn sonix(c: &Collection) -> bool {
    c.caps == Caps { page: 0xffff, usage: 0x0001, input: 65, output: 65, feature: 65 } && c.interface.is_none_or(|i| i == 3)
}

fn zywoo(c: &Collection) -> bool {
    c.caps == Caps { page: 0x0001, usage: 0x0000, input: 65, output: 65, feature: 0 }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let mut reading = mice::known(MICE, device).unwrap_or_else(|| Reading { certain: true, ..mice::unknown(device, "Pulsar") });
    if device.has(zywoo) {
        return mice::ask(device, reading, Access::Talk, zywoo, |port| {
            hid::ask(port, &[0x00, 0xb4], Duration::from_millis(900), |r| match r {
                [_, 0xb4, level @ 0..=100, _, _, _, 0x40, charging @ 0..=1, ..] => {
                    Some((*level, mice::power(*charging == 1, *level)))
                }
                _ => None,
            })
        });
    }
    let Some(mut port) = device.open(Access::Features, sonix) else { return vec![reading] };
    let level = ask(&mut *port, LEVEL).map(|answer| answer[0]).filter(|level| (1..=100).contains(level));
    let mut charging = reading.wired;
    if device.product == RECEIVER_1K {
        charging = level.is_some() && ask(&mut *port, CHARGING).is_some_and(|answer| answer[0] == 1);
        let whose = ask(&mut *port, WHOSE).map(|[a, b, c, d]| u32::from_be_bytes([b, a, d, c]));
        reading = mice::remembered(reading, whose.and_then(|number| mice::paired(MICE, number)));
    }
    match level {
        Some(level) => vec![reading.level(level).power(mice::power(charging, level))],
        None => vec![reading.power(if charging { Power::Charging } else { Power::OnBattery })],
    }
}

/// Send a question once, when the receiver is not busy with another one, and wait for its answer.
fn ask(port: &mut dyn Port, question: [u8; 3]) -> Option<[u8; 4]> {
    const PAUSE: Duration = Duration::from_millis(20);
    const WAITING: u8 = 2;
    let mut state = *port.get_feature(0)?.get(1)?;
    for _ in 0..10 {
        if state != WAITING {
            break;
        }
        port.pause(PAUSE);
        state = *port.get_feature(0)?.get(1)?;
    }
    if state == WAITING {
        return None;
    }
    let mut request = [0u8; 65];
    request[2..5].copy_from_slice(&question);
    let sum: u16 = question.iter().map(|byte| *byte as u16).sum();
    request[63..].copy_from_slice(&sum.to_le_bytes());
    if !port.set_feature(&request) {
        return None;
    }
    (0..20).find_map(|_| {
        port.pause(PAUSE);
        match port.get_feature(0)?.as_slice() {
            [_, 1, a, b, c, _, _, answer @ ..] if [*a, *b, *c] == question => answer.first_chunk().copied(),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};

    const SONIX: Caps = Caps { page: 0xffff, usage: 0x0001, input: 65, output: 65, feature: 65 };
    const ZYWOO: Caps = Caps { page: 0x0001, usage: 0x0000, input: 65, output: 65, feature: 0 };

    fn read_one(product: u16, caps: Caps, steps: &[fake::Step]) -> Reading {
        let device = fake::device(PULSAR, product, caps, steps);
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    fn free() -> fake::Step {
        Feature(hex("00 01"))
    }

    fn there_is(text: &str) -> fake::Step {
        Feature(hex(text))
    }

    fn asked(question: &str, sum: u8) -> fake::Step {
        let mut request = hex(&format!("00 00 {question}"));
        request.resize(63, 0);
        request.extend([sum, 0]);
        SetFeature(request)
    }

    #[test]
    fn a_receiver_says_level_charge_and_mouse() {
        let steps = [
            free(),
            asked("08 81 01", 0x8a),
            there_is("00 02 08 81 01"),
            there_is("00 01 08 82 01 00 00 01"), // another question
            there_is("00 01 08 81 01 00 00 5c"),
            there_is("00 01 08 81 01 00 00 5c"),
            asked("08 83 01", 0x8c),
            there_is("00 01 08 83 01 00 00 01"),
            there_is("00 01 08 83 01 00 00 01"),
            asked("01 84 04", 0x89),
            there_is("00 01 01 84 04 00 00 10 37 01 34"),
        ];
        let reading = read_one(0x5402, SONIX, &steps);
        assert_eq!((reading.level, reading.power), (Some(92), Power::Charging));
        assert_eq!((reading.name.as_str(), reading.id.as_str()), ("Pulsar Xlite V4", "3710:3401"));
    }

    #[test]
    fn a_busy_receiver_is_left_alone() {
        let busy = vec![there_is("00 02 08 81 01"); 11];
        assert_eq!(read_one(0x5403, SONIX, &busy).level, None);
        // Asleep: the question is sent once and only once.
        let mut steps = vec![free(), asked("08 81 01", 0x8a)];
        steps.extend(vec![there_is("00 05 08 81 01"); 20]);
        let reading = read_one(0x5403, SONIX, &steps);
        assert_eq!((reading.level, reading.certain, reading.name.as_str()), (None, true, "Pulsar wireless mouse"));
    }

    #[test]
    fn on_the_cable_it_charges() {
        let steps = [free(), asked("08 81 01", 0x8a), there_is("00 01 08 81 01 00 00 32")];
        let reading = read_one(0x3402, SONIX, &steps);
        assert_eq!((reading.level, reading.power, reading.wired), (Some(50), Power::Charging, true));
        // The receiver without its mouse says 255.
        let steps = [free(), asked("08 81 01", 0x8a), there_is("00 01 08 81 01 00 00 ff"), Silence];
        assert_eq!(read(&fake::device(PULSAR, 0x5404, SONIX, &steps))[0].level, None);
    }

    /// Captured by an owner, with the page of Pulsar at 100 %.
    #[test]
    fn zywoo_answers_b4() {
        let ask = Write(hex("00 b4"));
        let steps = [ask.clone(), Input(hex("00 b4 00")), Input(hex("00 b4 64 00 00 84 40 00"))];
        let reading = read_one(0x5405, ZYWOO, &steps);
        assert_eq!((reading.level, reading.power), (Some(100), Power::OnBattery));
        let reading = read_one(0x7401, ZYWOO, &[ask.clone(), Input(hex("00 b4 37 00 00 86 40 01"))]);
        assert_eq!((reading.level, reading.power, reading.id.as_str()), (Some(55), Power::Charging, "3710:5405"));
        assert_eq!(read_one(0x5405, ZYWOO, &[ask, Silence]).level, None);
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |product, caps| (DRIVER.supports)(&fake::device(PULSAR, product, caps, &[]));
        // The mice with CompX electronics, and the keyboards.
        assert!(!supports(0x5406, SONIX) && !supports(0x2401, ZYWOO));
        assert!(!supports(0x5402, Caps { usage: 0, ..SONIX }));
    }
}
