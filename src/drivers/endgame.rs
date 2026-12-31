//! Endgame Gear OP1w 4k and XM2w 4k, of the first and second version. The older XM2we and OP1we are
//! in [`super::areson`].
//!
//! Feature report A1 has the questions and the answers:
//!
//! ```text
//! A1 B4 00  ->  A1 ST .. LV MV MV    LV percentage, in byte 16   MV millivolts, the low byte first
//! A1 0E 00  ->  A1 ST .. 67 33 PP PP                             the product number of the mouse
//! ```
//!
//! ST is 1 when it is right, 3 when it is busy, 11 (hexadecimal) when the mouse does not answer, and
//! 8 when a question before failed. From then on every question fails until `A1 0F 0F` gets through.
//! The program of Endgame Gear sends that one before each question, but it does not let the mouse
//! sleep, so here it is only sent after an 8.
//!
//! On the cable the percentage follows the charger and not the battery until it says 100.
//!
//! Sources: [vole](https://github.com/johanneszab/vole) (`re/PROTOCOL.md`, measured on both versions
//! of the OP1w 4k), [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`endgame.cpp`) and [BatteryTray](https://github.com/qu1ncky/BatteryTray) (`mice_brands.rs`).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{Access, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "endgame", supports: |d| mice::known(MICE, d).is_some() && d.has(control), read };

/// One receiver for the four mice.
const MICE: &[Mouse] = &[
    mouse(0x3367_1970, 0x3367_1972, SOME),
    mouse(0x3367_1970, 0x3367_1984, SOME),
    mouse(0x3367_1970, 0x3367_1968, SOME),
    mouse(0x3367_1970, 0x3367_1982, SOME),
];
const SOME: &str = "Endgame Gear OP1w / XM2w 4k";

const NAMES: [(u16, &str); 4] = [
    (0x1972, "Endgame Gear OP1w 4k"),
    (0x1984, "Endgame Gear OP1w 4k v2"),
    (0x1968, "Endgame Gear XM2w 4k"),
    (0x1982, "Endgame Gear XM2w 4k v2"),
];

const REPORT: u8 = 0xa1;
const LEVEL: [u8; 3] = [REPORT, 0xb4, 0x00];
const MODEL: [u8; 3] = [REPORT, 0x0e, 0x00];
const RECOVER: [u8; 3] = [REPORT, 0x0f, 0x0f];
const RIGHT: u8 = 0x01;
const BUSY: u8 = 0x03;
const STUCK: u8 = 0x08;

fn control(c: &Collection) -> bool {
    (c.caps.page, c.caps.usage) == (0xff01, 0x0002) && c.caps.feature >= 64
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(reading) = mice::known(MICE, device) else { return Vec::new() };
    let wired = reading.wired;
    let called = |product: u16| {
        let name = NAMES.iter().find(|(number, _)| *number == product)?.1;
        Some(Reading { name: name.into(), ..reading.clone() })
    };
    let mut reading = mice::remembered(reading.clone(), called(device.product));
    let Some(mut port) = device.open(Access::Features, control) else { return vec![reading] };
    let mut level = ask(&mut *port, LEVEL);
    if level.is_some_and(|(state, _)| state == STUCK) && ask(&mut *port, RECOVER).is_some_and(|(state, _)| state == RIGHT) {
        level = ask(&mut *port, LEVEL);
    }
    let level = level.and_then(percentage);
    // Which mouse it is does not change often, so it is only asked once.
    if level.is_some()
        && reading.name == SOME
        && let Some((RIGHT, [0x67, 0x33, low, high])) = ask(&mut *port, MODEL)
    {
        reading = mice::remembered(reading, called(u16::from_le_bytes([low, high])));
    }
    vec![match level {
        Some(100) if wired => reading.level(100).power(Power::Full),
        _ if wired => reading.power(Power::Charging),
        Some(level) if level > 0 => reading.level(level),
        _ => reading,
    }]
}

/// Answers do not say to which question they are. The voltage tells that this one is right.
fn percentage((state, [level, low, high, _]): (u8, [u8; 4])) -> Option<u8> {
    let right = state == RIGHT && level <= 100 && (2_500..=5_500).contains(&u16::from_le_bytes([low, high]));
    right.then_some(level)
}

/// The state and the first bytes of data.
fn ask(port: &mut dyn Port, question: [u8; 3]) -> Option<(u8, [u8; 4])> {
    if !port.set_feature(&question) {
        return None;
    }
    [150, 150, 200].into_iter().find_map(|pause| {
        port.pause(Duration::from_millis(pause));
        let answer = port.get_short_feature(REPORT, 64)?;
        match (answer.get(..2)?, answer.get(16..20)?.try_into()) {
            (&[REPORT, state], Ok(data)) if state != BUSY => Some((state, data)),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{Caps, fake, fake::Step::*};

    const CONTROL: Caps = Caps { page: 0xff01, usage: 0x0002, input: 0, output: 0, feature: 1041 };

    fn read_one(product: u16, steps: &[fake::Step]) -> Reading {
        let device = fake::device(0x3367, product, CONTROL, steps);
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    fn answer(state: u8, data: &str) -> fake::Step {
        let mut answer = vec![0u8; 16];
        (answer[0], answer[1]) = (REPORT, state);
        answer.extend(hex(data));
        Feature(answer)
    }

    /// 50 % and 3795 mV are of the OP1w 4k v2 of the author of vole, like the rest of the answers.
    #[test]
    fn through_the_receiver_and_on_the_cable() {
        let ask = SetFeature(LEVEL.into());
        let recover = SetFeature(RECOVER.into());
        let steps = [
            ask.clone(),
            answer(BUSY, "00"),
            answer(RIGHT, "32 d3 0e"),
            SetFeature(MODEL.into()),
            answer(RIGHT, "67 33 84 19 83 19 01 07"),
        ];
        let reading = read_one(0x1970, &steps);
        assert_eq!(
            (reading.level, reading.power, reading.name.as_str()),
            (Some(50), Power::OnBattery, "Endgame Gear OP1w 4k v2")
        );
        // From now on it is known. Asleep, and what was there before is still there.
        let reading = read_one(0x1970, &[ask.clone(), answer(0x11, "32 d3 0e")]);
        assert_eq!((reading.level, reading.name.as_str()), (None, "Endgame Gear OP1w 4k v2"));
        // It was asleep the last time, and that left it stuck.
        let stuck = answer(STUCK, "01 01 01 d1 01 01 01 21");
        let steps =
            [ask.clone(), stuck.clone(), recover.clone(), answer(RIGHT, "01 01 01 d1"), ask.clone(), answer(RIGHT, "41 d3 0e")];
        assert_eq!(read_one(0x1970, &steps).level, Some(65));
        let steps = [ask.clone(), stuck, recover, answer(BUSY, "00"), answer(BUSY, "00"), answer(BUSY, "00")];
        assert_eq!(read_one(0x1970, &steps).level, None);
        // The answer to somebody else's question: the version of the receiver.
        assert_eq!(read_one(0x1970, &[ask.clone(), answer(RIGHT, "01 01 01 d1 01 01 01 21")]).level, None);
        assert_eq!(read_one(0x1970, &[ask, Silence, Silence, Silence]).level, None);

        // On the cable only a full battery has a level.
        let ask = SetFeature(LEVEL.into());
        let reading = read_one(0x1984, &[ask.clone(), answer(RIGHT, "37 d3 0e")]);
        assert_eq!(
            (reading.level, reading.power, reading.wired, reading.id.as_str()),
            (None, Power::Charging, true, "3367:1970")
        );
        let reading = read_one(0x1984, &[ask, answer(RIGHT, "64 68 10")]);
        assert_eq!((reading.level, reading.power, reading.name.as_str()), (Some(100), Power::Full, "Endgame Gear OP1w 4k v2"));
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |product, caps| (DRIVER.supports)(&fake::device(0x3367, product, caps, &[]));
        // The XM1 and OP1 8K have a cable and nothing else, the XM2we is other electronics, and
        // 1983 is an OP1w 4k v2 that waits for new firmware.
        assert!([0x1964, 0x1961, 0x1983].iter().all(|product| !supports(*product, CONTROL)));
        assert!(!supports(0x1970, Caps { page: 0xff02, ..CONTROL }));
    }
}
