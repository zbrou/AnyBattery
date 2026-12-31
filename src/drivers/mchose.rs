//! The newer MCHOSE keyboards, and the Royal Kludge R87 Pro V2, which has the same electronics.
//! The older ones are in [`aula`](super::aula).
//!
//! Two kinds of receivers, both in MCHOSE's own web program:
//!
//! - 3837:3033 and 19F5:8F0B, on FF31:0074. `55 05 00 38 38` reads the first 56 bytes of what the
//!   keyboard has stored, and byte 32 of them is the battery: seven bits of level, and the
//!   highest one while it charges. The answer is `AA 05 00`, the sum of the rest, the size and
//!   the bytes. The question can wake the keyboard up, and Windows takes that for a key, so it
//!   is asked very seldom.
//! - 3837:1015, report 4D on FF80:0001: flags, length, command, two more bytes, data and the
//!   exclusive or of all that from byte 2. Command 0904 is the battery (cable and level) and 0900
//!   is what the keyboard says about itself, with the level in the middle. Which one each model
//!   answers is what its owners measured.
//!
//! Sources: krisgfx9/Wireless-Device-Battery-Monitor (#1957), HeyOkay/HaloBattery (#458, #618),
//! ferloom/Wireless-Device-Battery-Monitor (#888, #996), evren-oct/vigil-watt
//! (docs/hardware/brands/mchose.md) and s0ng1v/Octans (#101, the R87 Pro V2).

use super::polite::{self, Answer};
use super::{Driver, id};
use crate::hid::{self, Access, Bus, Collection, HidDevice};
use crate::model::{Kind, Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "mchose", supports, read };

/// Gets level and power out of an answer.
type Accept = fn(&[u8]) -> Option<(u8, Power)>;

const SELDOM: Duration = Duration::from_secs(10 * 60);
/// Marks our questions, so that an answer to MCHOSE's program is not taken for ours.
const OURS: u8 = 0x21;

enum Question {
    Stored,
    Battery,
    About,
}
use Question::*;

/// Receiver, what it calls itself, name of the keyboard and what to ask.
/// Without a label, any keyboard behind that receiver.
const KEYBOARDS: &[(u16, u16, &str, &str, Question)] = &[
    (0x3837, 0x3033, "", "MCHOSE keyboard", Stored), // G75 V2, G87 V2 and K99 V3. The K87S does not answer.
    (0x19f5, 0x8f0b, "RK R87ProV2 2.4G", "Royal Kludge R87 Pro V2", Stored),
    (0x3837, 0x1015, "MCHOSE G87 V3 2.4G", "MCHOSE G87 V3", Battery),
    (0x3837, 0x1015, "MCHOSE G98 V3 2.4G", "MCHOSE G98 V3", Battery),
    (0x3837, 0x1015, "MCHOSE K87 V3 2.4G", "MCHOSE K87 V3", About),
];

fn known(device: &HidDevice) -> Option<(&'static str, &'static Question)> {
    let found = KEYBOARDS.iter().find(|k| device.is(k.0, k.1) && (k.2.is_empty() || k.2 == device.label.trim()))?;
    Some((found.3, &found.4))
}

fn talks(kind: &Question) -> impl Fn(&Collection) -> bool + use<> {
    let (page, usage, length) = if matches!(kind, Stored) { (0xff31, 0x74, 65) } else { (0xff80, 1, 64) };
    move |c| c.caps.page == page && c.caps.usage == usage && (c.caps.input, c.caps.output, c.caps.feature) == (length, length, 0)
}

fn supports(device: &HidDevice) -> bool {
    device.bus == Bus::Usb && known(device).is_some_and(|(_, kind)| device.has(talks(kind)))
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some((name, kind)) = known(device) else { return Vec::new() };
    // "MCHOSE K99 V3 2.4G"
    let label = device.label.trim().trim_end_matches("2.4G").trim_end();
    let several = name == KEYBOARDS[0].3;
    let mut blank = Reading::new(id(device), if several && !label.is_empty() { label } else { name }, Kind::Keyboard);
    if several {
        blank = blank.unsure();
    }
    let every = if matches!(kind, Stored) { SELDOM } else { polite::USUAL };
    polite::read(device, every, blank.clone(), |_| {
        let Some(mut port) = device.open(Access::Talk, talks(kind)) else { return Answer::Off };
        let port = &mut *port;
        let (question, accept): (&[u8], Accept) = match kind {
            Stored => (&[0, 0x55, 5, 0, 0x38, 0x38], stored),
            Battery => (&[0x4d, 1, 3, 0, 4, 9, 0, OURS, 0x0e ^ OURS], battery),
            About => (&[0x4d, 1, 1, 0, 0, 9, 0, 0, 0x08], about),
        };
        let mut ask = || hid::ask(port, question, Duration::from_millis(400), accept);
        match ask().or_else(ask) {
            // Some say 100 as soon as the cable is in.
            Some((level, Power::Charging)) => Answer::Is(blank.level(level.min(99)).power(Power::Charging)),
            Some((level, power)) => Answer::Is(blank.level(level).power(power)),
            None => Answer::Silence,
        }
    })
}

/// `00 | AA 05 00 sum | 38 00 00 00 | 56 bytes`
fn stored(answer: &[u8]) -> Option<(u8, Power)> {
    let [0, 0xaa, 5, 0, check, body @ ..] = answer else { return None };
    let body = body.get(..4 + 0x38)?;
    if body[..3] != [0x38, 0, 0] || body.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte)) != *check {
        return None;
    }
    let battery = body[4 + 0x20];
    let level = battery & 0x7f;
    (1..=100).contains(&level).then_some((level, if battery & 0x80 != 0 { Power::Charging } else { Power::OnBattery }))
}

/// `4D 01 03 02 04 09 00 | ours | cable, level`
fn battery(answer: &[u8]) -> Option<(u8, Power)> {
    match answer {
        [0x4d, 1, 3, 2, 4, 9, 0, OURS, cable @ 0..=2, level @ 1..=100, ..] => Some((*level, power(*cable))),
        _ => None,
    }
}

/// `4D 01 01 14 00 09 00 00 | 20 bytes | check`. In the data: [0..4] maker and model, [10] the
/// connection, [11] the cable and [12] the level.
fn about(answer: &[u8]) -> Option<(u8, Power)> {
    let [0x4d, 1, body @ ..] = answer else { return None };
    let (body, rest) = body.split_at_checked(6 + 20)?;
    if body[1..4] != [20, 0, 9] || rest.first() != Some(&body.iter().fold(0, |check, byte| check ^ byte)) {
        return None;
    }
    match body[6..] {
        [0x37, 0x38, _, _, _, _, _, _, _, _, 1 | 2, cable @ 0..=2, level @ 1..=100, ..] => Some((level, power(cable))),
        _ => None,
    }
}

fn power(cable: u8) -> Power {
    match cable {
        0 => Power::OnBattery,
        1 => Power::Charging,
        _ => Power::Full,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*, fake::hex};

    const STORED: Caps = Caps { page: 0xff31, usage: 0x74, input: 65, output: 65, feature: 0 };
    const REPORT_4D: Caps = Caps { page: 0xff80, usage: 1, input: 64, output: 64, feature: 0 };

    fn receiver(product: u16, label: &str, steps: &[Step]) -> HidDevice {
        let mut device = fake::device(0x3837, product, if product == 0x3033 { STORED } else { REPORT_4D }, steps);
        device.label = label.into();
        device
    }

    /// What a real G87 V2 has stored (vigil-watt), with this battery.
    fn stored_with(battery: u8) -> Vec<u8> {
        let mut body = hex("38 00 00 00 \
            50 00 aa bb 01 01 00 01 02 64 00 00 00 00 ff 55 00 00 00 00 ff 00 00 00 00 64 01 01 01 ff 00 00 \
            5a 00 02 06 00 01 01 00 ff ff ff ff 10 10 10 10 10 10 10 10 10 10 10 10");
        body[4 + 0x20] = battery;
        let sum = body.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        [&[0, 0xaa, 5, 0, sum][..], &body].concat()
    }

    #[test]
    fn reads_what_is_stored() {
        let question = Write(hex("00 55 05 00 38 38"));
        for (battery, expected) in [
            (0x5a, Some((90, Power::OnBattery))),
            (0xce, Some((78, Power::Charging))),
            (0x64, Some((100, Power::OnBattery))),
            (0xe4, Some((99, Power::Charging))), // a G75 V2 says this with any battery
            (0x00, None),
            (0x65, None),
        ] {
            let steps =
                [question.clone(), Input(hex("00 fa fb 07 4e 00")), Input(stored_with(battery)), question.clone(), Silence];
            let reading = &read(&receiver(0x3033, "MCHOSE K99 V3 2.4G", &steps))[0];
            assert_eq!(reading.name, "MCHOSE K99 V3");
            assert_eq!(reading.level.map(|l| (l, reading.power)), expected);
        }
        let mut wrong = stored_with(0x5a);
        wrong[4] ^= 1;
        assert_eq!(stored(&wrong), None);
        assert_eq!(stored(&stored_with(0x5a)[..60]), None);
        assert_eq!(stored(&hex("00 55 05 00 38 38 00 00 00")), None);
    }

    /// Captures of a G98 V3 (ferloom#996) and of a K87 V3 without and with the cable (HaloBattery#618).
    #[test]
    fn reads_the_third_version() {
        let steps = [
            Write(hex("4d 01 03 00 04 09 00 21 2f")),
            Input(hex("4d 01 03 02 04 09 00 07 00 11")), // for another program
            Input(hex("4d 01 03 02 04 09 00 21 00 40")),
        ];
        let reading = &read(&receiver(0x1015, "MCHOSE G98 V3 2.4G", &steps))[0];
        assert_eq!((&*reading.name, reading.level, reading.power), ("MCHOSE G98 V3", Some(64), Power::OnBattery));

        let question = Write(hex("4d 01 01 00 00 09 00 00 08"));
        for (answer, level, power) in [
            ("37 38 23 20 03 02 00 00 00 10 02 00 55 00 0c e4 00 d5 6a 6c 6d", 85, Power::OnBattery),
            ("37 38 23 20 03 02 00 00 00 10 02 01 63 00 0c e4 00 d5 6a 6c 5a 00 00 5a", 99, Power::Charging),
        ] {
            let answer = [hex("4d 01 01 14 00 09 00 00"), hex(answer)].concat();
            let mut wrong = answer.clone();
            wrong[20] -= 1;
            assert_eq!(about(&wrong), None);
            let device = receiver(0x1015, "MCHOSE K87 V3 2.4G", &[question.clone(), Input(answer)]);
            let reading = &read(&device)[0];
            assert_eq!((&*reading.name, reading.level, reading.power), ("MCHOSE K87 V3", Some(level), power));
        }
    }

    #[test]
    fn one_that_is_off_has_no_level() {
        let question = Write(vec![0x4d]);
        let device = receiver(0x1015, "MCHOSE K87 V3 2.4G", &[question.clone(), Silence, question, Silence]);
        assert_eq!(read(&device)[0].level, None);
        assert_eq!(device.fake.unwrap().left(), 0);
    }

    #[test]
    fn asks_only_keyboards_that_were_measured() {
        for (vendor, product, label, name, kind) in KEYBOARDS {
            let mut device = fake::device(*vendor, *product, if matches!(kind, Stored) { STORED } else { REPORT_4D }, &[]);
            device.label = label.to_string();
            assert!(supports(&device), "{name}");
            assert_eq!(KEYBOARDS.iter().filter(|k| k.3 == *name || (k.0, k.1, k.2) == (*vendor, *product, *label)).count(), 1);
        }
        assert!(!supports(&receiver(0x1015, "MCHOSE G75 V3 2.4G", &[])));
        assert!(!supports(&receiver(0x1018, "MCHOSE A7 V3 Ultra+", &[])));
        assert!(!supports(&fake::device(0x19f5, 0x8f0b, STORED, &[])));
        assert!(!supports(&fake::device(0x3837, 0x3033, REPORT_4D, &[])));
        assert!(!supports(&fake::device(0x320f, 0x504a, STORED, &[])));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..receiver(0x3033, "", &[]) }));
    }
}
