//! Mice that share a factory (their receivers say XCTECH or SSCYPL, and "Wireless-Receiver"): AJAZZ
//! AJ179, AULA SC580, Delux M800, Machenike M7 Pro, Inphic IN9, Valkyrie VK M3, Lenovo Legion M6X,
//! the first Ninjutso Sora and others. The mouse says which one it is with a few letters.
//!
//! There are two ways to ask, depending on the product:
//!
//! - Reports of 32 bytes. The receiver answers this one by itself, without waking the mouse up:
//!
//! ```text
//! 00 10 00 00  or  00 30 00 01  ->  00 CC SS .. LL MM MM MM MM .. .. .. .. PP LV TH .. .. SUM
//! SS 0 right, 2 the mouse is away    LL length    MM model    PP power    LV percentage
//! TH 0 when the mouse is away    SUM, in byte 32, is what the bytes 5 to 31 add up to
//! ```
//!
//! - Feature report 0x0C: `0C 01 20 00 NN`. Byte 6 is zero while there is nothing to tell, 8 to 11
//!   are the model, 18 the percentage and 19 the power. NN has to change every time: when it is the
//!   same as the last one, the answer is all zeros.
//!
//! The power is 0 on battery, 1 charging and 2 full. While it charges the percentage is 100 whatever
//! the battery has, so then it is not shown. On the cable the mouse is another device, and its
//! receiver says that it is away.
//!
//! Sources: [aj179-linux](https://github.com/Rockeyxx/aj179-linux) (`docs/PROTOCOL.md`),
//! [aula-sc580-cli](https://github.com/noonomyen/aula-sc580-cli) (`PROTOCOL.md`),
//! [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) (`misc_mice.cpp`,
//! `aula.cpp`), [its version in Rust](https://github.com/ferloom/Wireless-Device-Battery-Monitor)
//! (`delux.rs`, `ajazz_aj179.rs`), [BatteryTray](https://github.com/qu1ncky/BatteryTray)
//! (`mice_platforms.rs`) and [vigil-watt](https://github.com/evren-oct/vigil-watt) (`inphic.md`).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::time::Duration;

pub const DRIVER: Driver = Driver {
    name: "xctech",
    supports: |d| {
        mice::known(BY_REPORT, d).is_some() && d.has(reports) || mice::known(BY_FEATURE, d).is_some() && d.has(features)
    },
    read,
};

#[rustfmt::skip]
const BY_REPORT: &[Mouse] = &[
    mouse(0x249a_5c2f, 0x248a_5c2e, "AJAZZ wireless mouse"),
    mouse(0x249a_5c2f, 0x248a_5d2e, "AJAZZ wireless mouse"),
    mouse(0x249a_5c2f, 0x248a_5e2e, "AJAZZ wireless mouse"),
    mouse(0x089d_062f, 0x088d_062e, "AULA wireless mouse"),
];

#[rustfmt::skip]
const BY_FEATURE: &[Mouse] = &[
    mouse(0x248a_5b2f, 0x248a_5b2e, "Delux wireless mouse"),
    mouse(0x248d_5b5f, 0x248d_5b5e, "AULA SC580 SE"),
    mouse(0x17ef_61af, 0,           "Lenovo Legion M6X"),
    mouse(0x17ef_61b7, 0,           "Lenovo Legion M6X Pro"),
    mouse(0x088d_052f, 0x088d_052e, "Fuhlen wireless mouse"),
];

/// The vendor numbers with the other question.
const AULA: [u16; 2] = [0x088d, 0x089d];

/// Some models have five letters, and the first four are enough.
#[rustfmt::skip]
const MODELS: &[(&[u8; 4], &str)] = &[
    (b"M179", "AJAZZ AJ179"), (b"N625", "AJAZZ AJ179 V2 MAX"), (b"M220", "Valkyrie VK M3 Lite"), (b"E023", "Valkyrie VK M3"),
    (b"M910", "Inphic IN9"), (b"G300", "Red Square Airox SE"), (b"M137", "AULA SC580"), (b"M156", "EWEADN S9"),
    (b"M302", "EWEADN H2"), (b"M800", "Delux M800"), (b"M802", "Delux M800 Pro"), (b"M263", "Machenike M7 Pro"),
    (b"M909", "Inphic IN9"), (b"M360", "AULA SC360"),
];

/// Each brand describes the same reports in its own way.
fn reports(c: &Collection) -> bool {
    matches!((c.caps.page, c.caps.usage), (0x0001 | 0xff02, 0x0000) | (0xff01, 0x0010))
        && (c.caps.input, c.caps.output) == (33, 33)
}

fn features(c: &Collection) -> bool {
    (c.caps.page, c.caps.usage) == (0xff00, 0x0001) && c.caps.feature == 33
}

/// What the mouse says of itself.
struct Status {
    model: [u8; 4],
    power: u8,
    level: u8,
    there: bool,
}

/// The receiver answers that its mouse is asleep, too far or switched off.
const AWAY: Status = Status { model: [0; 4], power: 0, level: 0, there: false };

fn read(device: &HidDevice) -> Vec<Reading> {
    let (reading, status) = if let Some(reading) = mice::known(BY_REPORT, device) {
        let question = if AULA.contains(&device.vendor) { [0, 0x30, 0, 1, 0] } else { [0, 0x10, 0, 0, 0] };
        let port = device.open(Access::Talk, reports);
        (reading, port.and_then(|mut port| ask(&mut *port, question).or_else(|| ask(&mut *port, question))))
    } else if let Some(reading) = mice::known(BY_FEATURE, device) {
        let port = device.open(Access::Features, features);
        (reading, port.and_then(|mut port| ask_by_feature(&mut *port)))
    } else {
        return Vec::new();
    };
    // The first Sora is a Delux inside, and its receiver says who it is.
    let sora = device.label.to_lowercase().contains("sora").then_some("Ninjutso Sora");
    let model = status.as_ref().and_then(|status| MODELS.iter().find(|(model, _)| **model == status.model));
    let said = sora.or(model.map(|(_, name)| *name)).map(|name| Reading { name: name.into(), ..reading.clone() });
    let reading = mice::remembered(reading, said);
    let Some(status) = status.filter(|status| status.there || reading.wired) else { return vec![reading] };
    vec![match (status.power, status.level) {
        (1, _) => reading.power(Power::Charging),
        (2, _) => reading.level(100).power(Power::Full),
        (_, level @ 1..=100) => reading.level(level),
        _ => reading,
    }]
}

fn ask(port: &mut dyn Port, question: [u8; 5]) -> Option<Status> {
    let [_, command, ..] = question;
    hid::ask(port, &question, Duration::from_millis(450), |r| match r.get(..33)? {
        [_, c, 2, ..] if *c == command => Some(AWAY),
        // Our own question can come back, and there the length is zero.
        [_, c, 0, _, 1..=27, m, o, d, e, _, _, _, _, power, level, there, .., sum] if *c == command => {
            let right = r[5..32].iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte)) == *sum;
            right.then_some(Status { model: [*m, *o, *d, *e], power: *power, level: *level, there: *there != 0 })
        }
        _ => None,
    })
}

fn ask_by_feature(port: &mut dyn Port) -> Option<Status> {
    static LAST: AtomicU8 = AtomicU8::new(0);
    // The first answer after a while is often empty, or the number was the one that it had.
    for _ in 0..3 {
        let number = LAST.load(Relaxed) % 255 + 1;
        LAST.store(number, Relaxed);
        let status = hid::ask_by_feature(port, &[0x0c, 0x01, 0x20, 0x00, number], Duration::from_millis(30), 2, |r| match r {
            [0x0c, _, 0x20, 0, _, _, 1..=27, _, m, o, d, e, _, _, _, _, _, _, level, power, ..] if *level > 0 || *power > 0 => {
                Some(Status { model: [*m, *o, *d, *e], power: *power, level: *level, there: true })
            }
            _ => None,
        });
        if status.is_some() {
            return status;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{Caps, fake, fake::Step::*};

    const REPORTS: Caps = Caps { page: 0x0001, usage: 0x0000, input: 33, output: 33, feature: 0 };
    const FEATURES: Caps = Caps { page: 0xff00, usage: 0x0001, input: 0, output: 0, feature: 33 };

    fn read_one(vendor: u16, product: u16, label: &str, caps: Caps, steps: &[fake::Step]) -> Reading {
        let device = HidDevice { label: label.into(), ..fake::device(vendor, product, caps, steps) };
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// An answer with its sum, from the bytes that are not zero.
    fn frame(start: &str) -> fake::Step {
        let mut frame = hex(start);
        frame.resize(33, 0);
        frame[32] = frame[5..32].iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        Input(frame)
    }

    /// Captured from an AJ179 at 81 %, and at 82 % when it was asleep.
    #[test]
    fn aj179_by_its_receiver() {
        let ask = Write(hex("00 10 00 00 00"));
        let awake = "00 10 00 01 0b 4d 31 37 39 00 00 95 01 00 51 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 d6";
        let reading = read_one(0x249a, 0x5c2f, "Wireless-Receiver", REPORTS, &[ask.clone(), Input(hex(awake))]);
        assert_eq!((reading.level, reading.power, reading.name.as_str()), (Some(81), Power::OnBattery, "AJAZZ AJ179"));
        let asleep = "00 10 00 01 0b 4d 31 37 39 00 00 95 01 00 52 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 d6";
        assert_eq!(read_one(0x249a, 0x5c2f, "", REPORTS, &[ask.clone(), Input(hex(asleep))]).level, None);
        assert_eq!(read_one(0x249a, 0x5c2f, "", REPORTS, &[ask.clone(), Input(hex("00 10 02 00"))]).level, None);
        let steps = [
            ask.clone(),
            Input(hex("00 10 00 00 00")),               // our own question
            Input(hex(&awake.replace(" 51 ", " 50 "))), // it does not add up
            Input(hex("00 c0 01 52")),                  // it has just woken up
            Input(hex("00 10 01 00")),                  // it is busy
            Silence,
            ask,
            Input(hex(awake)),
        ];
        assert_eq!(read_one(0x249a, 0x5c2f, "", REPORTS, &steps).level, Some(81));
    }

    /// A Valkyrie VK M3 Lite by its receiver and on its cable, an AULA SC580 and an AJ179 V2 MAX.
    #[test]
    fn its_relatives_say_who_they_are() {
        let ask = Write(hex("00 10 00 00 00"));
        let answer = frame("00 10 00 01 0b 4d 32 32 30 84 01 11 01 00 4e 01");
        let reading = read_one(0x249a, 0x5c2f, "", REPORTS, &[ask.clone(), answer]);
        assert_eq!((reading.level, reading.name.as_str()), (Some(78), "Valkyrie VK M3 Lite"));
        let answer = frame("00 10 00 01 0b 4d 32 32 30 17 03 11 01 01 64 01");
        let reading = read_one(0x248a, 0x5d2e, "", REPORTS, &[ask.clone(), answer]);
        assert_eq!((reading.level, reading.power, reading.wired), (None, Power::Charging, true));
        assert_eq!(reading.id, "249a:5c2f");
        let answer = frame("00 10 00 01 0b 4e 36 32 35 00 00 11 01 00 4b 01");
        assert_eq!(read_one(0x249a, 0x5c2f, "", REPORTS, &[ask, answer]).level, Some(75));
    }

    #[test]
    fn sc580_has_its_own_question() {
        let page = Caps { page: 0xff02, ..REPORTS };
        let ask = Write(hex("00 30 00 01 00"));
        let answer = frame("00 30 00 01 0b 4d 31 33 37 01 16 11 aa 00 48 01");
        let reading = read_one(0x089d, 0x062f, "", page, &[ask.clone(), answer]);
        assert_eq!((reading.level, reading.name.as_str()), (Some(72), "AULA SC580"));
        let answer = frame("00 30 00 01 0b 4d 31 33 37 01 16 11 aa 02 64 01");
        let reading = read_one(0x088d, 0x062e, "", page, &[ask.clone(), answer]);
        assert_eq!((reading.level, reading.power, reading.id.as_str()), (Some(100), Power::Full, "089d:062f"));
        // The answer to a question of its program.
        let other = frame("00 13 00 01 19 16 10 00 00 00 20 00 00 00 30");
        assert_eq!(read_one(0x089d, 0x062f, "", page, &[ask.clone(), other, Silence, ask, Silence]).level, None);
    }

    /// Captured from a Machenike M7 Pro at 53 % and while it charged, and from an Inphic IN9 at 81 %.
    #[test]
    fn m800_and_its_relatives() {
        let ask = SetFeature(hex("0c 01 20 00"));
        let answer = Feature(hex("0c 01 20 00 03 01 10 00 4d 32 36 33 27 01 00 95 36 ff 35 00"));
        let reading = read_one(0x248a, 0x5b2f, "Wireless-Receiver", FEATURES, &[ask.clone(), answer]);
        assert_eq!((reading.level, reading.power, reading.name.as_str()), (Some(53), Power::OnBattery, "Machenike M7 Pro"));
        let answer = Feature(hex("0c 01 20 00 04 01 10 00 4d 32 36 33 27 01 00 95 36 ff 64 01"));
        let reading = read_one(0x248a, 0x5b2f, "", FEATURES, &[ask.clone(), answer]);
        assert_eq!((reading.level, reading.power), (None, Power::Charging));
        let answer = Feature(hex("0c 01 20 00 01 01 10 00 4d 39 30 39 34 01 00 25 14 ff 51 00 ff 01"));
        let reading = read_one(0x248a, 0x5b2f, "", FEATURES, &[ask.clone(), answer]);
        assert_eq!((reading.level, reading.name.as_str()), (Some(81), "Inphic IN9"));
        // Nothing yet, then a level that is not there yet, and the third time it is.
        let empty = Feature(hex("0c 01 20 00 07"));
        let soon = Feature(hex("0c 01 20 00 08 01 10 00 4d 38 30 32 27 01 00 95 36 ff 00 00"));
        let full = Feature(hex("0c 01 20 00 09 01 10 00 4d 38 30 32 27 01 00 95 36 ff 64 02"));
        let steps = [ask.clone(), Silence, empty, ask.clone(), soon.clone(), soon, ask.clone(), full];
        let reading = read_one(0x248a, 0x5b2e, "", FEATURES, &steps);
        assert_eq!((reading.level, reading.power, reading.name.as_str()), (Some(100), Power::Full, "Delux M800 Pro"));
        let away = [ask.clone(), Silence, Silence, ask.clone(), Silence, Silence, ask, Silence, Silence];
        assert_eq!(read_one(0x17ef, 0x61af, "", FEATURES, &away).level, None);
    }

    /// When the number is the one of the last time, they answer with zeros.
    #[test]
    fn the_number_is_always_another() {
        struct Numbers(Vec<u8>);
        impl Port for Numbers {
            fn caps(&self) -> Caps {
                FEATURES
            }
            fn write(&mut self, _: &[u8]) -> bool {
                false
            }
            fn set_output(&mut self, _: &[u8]) -> bool {
                false
            }
            fn read(&mut self, _: Duration) -> Option<Vec<u8>> {
                None
            }
            fn get_input(&mut self, _: u8) -> Option<Vec<u8>> {
                None
            }
            fn set_feature(&mut self, report: &[u8]) -> bool {
                self.0.push(report[4]);
                true
            }
            fn get_feature(&mut self, _: u8) -> Option<Vec<u8>> {
                None
            }
            fn flush(&mut self) {}
            fn pause(&mut self, _: Duration) {}
        }
        let mut port = Numbers(Vec::new());
        for _ in 0..200 {
            assert!(ask_by_feature(&mut port).is_none());
        }
        assert!(port.0.iter().all(|number| *number > 0));
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(BY_REPORT);
        mice::check(BY_FEATURE);
        for (i, (code, name)) in MODELS.iter().enumerate() {
            assert!(MODELS[i + 1..].iter().all(|(other, _)| other != code), "{name} is twice");
        }
        let supports = |vendor, product, caps| (DRIVER.supports)(&fake::device(vendor, product, caps, &[]));
        assert!(supports(0x249a, 0x5c2f, Caps { page: 0xff01, usage: 0x0010, ..REPORTS })); // MEETION
        assert!(!supports(0x248a, 0xff4c, REPORTS) && !supports(0x248a, 0x8266, FEATURES));
        assert!(!supports(0x248a, 0x5b2f, REPORTS) && !supports(0x249a, 0x5c2f, FEATURES));
        assert!(!supports(0x248a, 0x5b2f, Caps { feature: 8, ..FEATURES }));
    }
}
