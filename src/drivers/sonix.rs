//! Keyboards on SONiX receivers: AULA F108 Pro and F87 Pro V2, AJAZZ AK820 Max and AK980 Pro,
//! GANSS, Attack Shark X85 and X66, WEIKAV NUT75, LANGTU T87 and others.
//!
//! The receiver has a collection of 32 bytes in both directions, FF60:0061 (FF80:0001 on
//! 0C45:FEFC), and there are two questions. Each keyboard knows one of them or both:
//!
//! - Short: `20 01`, with the sum of the bytes at the end. The answer is `20 01 00` and the level.
//! - Long: `AA 10 18`, the first 24 bytes of what the keyboard says about itself. The answer is
//!   `55 10 18`, five more bytes and the data: [17] is the level and [18] the cable.
//!
//! A level of zero is a keyboard that is off, that is not on 2.4 GHz or that knows only the other
//! question.
//!
//! Three keyboards that are not from SONiX have the same collection and are here too: two with a
//! wireless module of Gsky, which are asked for their settings (`05 01 01 0A 07 8B`, and the ninth
//! byte of the answer is the level), and the URX Core75, which gives it as number 7 of the values
//! of its own that VIA can read (`08 00 07`).
//!
//! **Only receivers that say a name of this list are asked**, except on 0C45:FEFC, where the
//! collection is enough. The numbers belong to SONiX and to Apple, and many other keyboards use
//! them. The screen of a JamesDonkey RS2 stopped after somebody asked everything with these numbers
//! (battery-hub#679), and others always answer with zero.
//!
//! Sources: donglover69/sonix-keyboard-studio (README), HeyOkay/HaloBattery (docs/protocols.md; #379,
//! #723, #726), krisgfx9/Wireless-Device-Battery-Monitor (drivers/sonix.cpp; #2854), ferloom's
//! (#968), evren-oct/vigil-watt (docs/hardware/brands/ganss.md, eweadn.md), JKWTCN/BatteryMonitor,
//! OpenMouse-Project/keyboard-protocol (docs/aula-hfd-support.md), s0ng1v/Octans. For Gsky, HaloBattery
//! (#460) and ferloom's (#860), each one with the keyboard of its owner. For URX, HaloBattery (#245).

use super::polite::{self, ANY, Answer};
use super::{Driver, id};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "sonix", supports, read };

#[derive(Clone, Copy)]
enum Question {
    Short,
    /// With this many bytes of data.
    Long(u8),
    /// With this report number.
    Gsky(u8),
    Via,
}
use Question::*;

struct Keyboard {
    id: (u16, u16),
    /// What its receiver calls itself.
    label: &'static str,
    name: &'static str,
    /// What to ask, one after another, until there is an answer.
    questions: &'static [Question],
}

const fn keyboard(id: (u16, u16), label: &'static str, name: &'static str, questions: &'static [Question]) -> Keyboard {
    Keyboard { id, label, name, questions }
}

const FEFE: (u16, u16) = (0x0c45, 0xfefe);
const FEFC: (u16, u16) = (0x0c45, 0xfefc);
const FEF9: (u16, u16) = (0x0c45, 0xfef9);
const APPLE: (u16, u16) = (0x05ac, 0x024f);
const GSKY: (u16, u16) = (0x342d, 0xe411);

/// Twice, because the first question can get lost while the connection wakes up.
const SHORT: &[Question] = &[Short, Short];
const LONG: &[Question] = &[Long(24), Long(24)];

const KEYBOARDS: &[Keyboard] = &[
    keyboard(FEFE, "2.4G Dongle", ANY, &[Short, Long(24), Short]), // Attack Shark X85, EWEADN X87
    keyboard(FEFE, "AJAZZ AK820MAX", "AJAZZ AK820 Max Plus", LONG),
    keyboard(FEFE, "AJAZZ AK980 PRO 2.4G", "AJAZZ AK980 Pro", SHORT),
    keyboard(FEFE, "AULA F87ProV2D Dongle", "AULA F87 Pro V2", LONG),
    keyboard(FEFE, "GS3075T 2.4G", "GANSS GS3075T", LONG),
    keyboard(FEFE, "Langtu T87-2.4G", "LANGTU T87", LONG),
    keyboard(FEFE, "X66 2.4G", "Attack Shark X66", SHORT),
    keyboard(FEFC, "MINI60HE MAX Dongle", "AULA MINI60 HE Max", LONG),
    keyboard(FEFC, "", ANY, &[Long(0), Long(24), Long(0)]), // AULA F87 Pro V2C, AJAZZ AK820 Max, LANGTU T87 Ultra
    keyboard(FEF9, "NUT75 2.4G", "WEIKAV NUT75", LONG),
    keyboard(APPLE, "AJAZZ AK820 MAX 2.4G", "AJAZZ AK820 Max", SHORT),
    keyboard(APPLE, "F108Pro Dongle", "AULA F108 Pro", SHORT),
    keyboard(APPLE, "GS3104T-PRO 2.4G", "GANSS GS3104T Pro", LONG),
    keyboard(APPLE, "GS3108T-PRO 2.4G", "GANSS GS3108T Pro", SHORT),
    keyboard(GSKY, "ONIONITE87_2.4G", "Dark Project ALU87A Onionite", &[Gsky(0), Gsky(0)]),
    keyboard(GSKY, "RSQ_20055_2.4G", "Red Square Alumix TKL", &[Gsky(7), Gsky(7)]),
    keyboard((0x36b0, 0x3002), "URX Core75 Wireless", "URX Core75", &[Via, Via]),
];

/// The keyboard with this name. On FEFC the collection is enough, whatever the name.
fn known(device: &HidDevice) -> Option<&'static Keyboard> {
    // One of them says its name with two spaces in some batches.
    let same = |label: &str| label.split_whitespace().eq(device.label.split_whitespace());
    KEYBOARDS.iter().find(|k| device.is(k.id.0, k.id.1) && (same(k.label) || k.label.is_empty()))
}

fn talks(device: &HidDevice) -> impl Fn(&Collection) -> bool + use<> {
    let (page, usage) = if device.is(FEFC.0, FEFC.1) { (0xff80, 1) } else { (0xff60, 0x61) };
    move |c| c.caps.page == page && c.caps.usage == usage && (c.caps.input, c.caps.output, c.caps.feature) == (33, 33, 0)
}

fn supports(device: &HidDevice) -> bool {
    device.bus == Bus::Usb && known(device).is_some() && device.has(talks(device))
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(keyboard) = known(device) else { return Vec::new() };
    let shared = keyboard.name == ANY;
    let name = if shared && !device.label.is_empty() && device.label != keyboard.label { &device.label } else { keyboard.name };
    let mut blank = Reading::new(id(device), name, Kind::Keyboard);
    if shared {
        blank = blank.unsure();
    }
    polite::read(device, polite::USUAL, blank.clone(), |_| {
        let Some(mut port) = device.open(Access::Talk, talks(device)) else { return Answer::Off };
        match keyboard.questions.iter().find_map(|q| ask(&mut *port, *q)) {
            Some((level, power)) => Answer::Is(blank.level(level).power(power)),
            None => Answer::Silence,
        }
    })
}

fn ask(port: &mut dyn Port, question: Question) -> Option<(u8, Power)> {
    let mut report = [0; 33];
    match question {
        Short => {
            report[..3].copy_from_slice(&[0, 0x20, 0x01]);
            report[32] = 0x21;
        }
        Long(bytes) => report[..4].copy_from_slice(&[0, 0xaa, 0x10, bytes]),
        Gsky(number) => report[..7].copy_from_slice(&[number, 5, 1, 1, 0x0a, 7, 0x8b]),
        Via => report[..4].copy_from_slice(&[0, 8, 0, 7]),
    }
    let accept = |answer: &[u8]| {
        let (level, power) = match (question, answer) {
            (Short, [0, 0x20, 0x01, 0, level, ..]) | (Via, [0, 8, 0, 7, level, ..]) => (*level, Power::OnBattery),
            (Long(_), [0, 0x55, 0x10, _, 0, 0, _, _, _, data @ ..]) => match data.get(17..19)? {
                [level, 0] => (*level, Power::OnBattery),
                [100, 1] => (100, Power::Full),
                [level, 1 | 2] => (*level, Power::Charging),
                _ => return None,
            },
            // It goes up to 103.
            (Gsky(number), [n, 5, 0xa1, 1, 0x0a, 7, 0x8b, _, _, level @ ..=103, ..]) if *n == number => {
                ((*level).min(100), Power::OnBattery)
            }
            _ => return None,
        };
        (1..=100).contains(&level).then_some((level, power))
    };
    hid::ask(port, &report, Duration::from_millis(300), accept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*, fake::hex};

    const CAPS: Caps = Caps { page: 0xff60, usage: 0x61, input: 33, output: 33, feature: 0 };
    const FEFC_CAPS: Caps = Caps { page: 0xff80, usage: 1, ..CAPS };

    fn receiver(id: (u16, u16), label: &str, steps: &[Step]) -> HidDevice {
        let mut device = fake::device(id.0, id.1, if id == FEFC { FEFC_CAPS } else { CAPS }, steps);
        device.label = label.into();
        device
    }

    fn short() -> Step {
        let mut report = vec![0; 33];
        (report[1], report[2], report[32]) = (0x20, 0x01, 0x21);
        Write(report)
    }

    fn long(bytes: u8) -> Step {
        Write([&[0, 0xaa, 0x10, bytes][..], &[0; 29]].concat())
    }

    /// What real keyboards answered.
    #[test]
    fn reads_real_keyboards() {
        for (id, label, name, question, answer, level) in [
            (APPLE, "GS3108T-PRO 2.4G", "GANSS GS3108T Pro", short(), "00 20 01 00 64", 100),
            (APPLE, "F108Pro Dongle", "AULA F108 Pro", short(), "00 20 01 00 21", 33),
            (FEFE, "AJAZZ AK980 PRO 2.4G", "AJAZZ AK980 Pro", short(), "00 20 01 00 36", 54),
            (FEFE, "2.4G Dongle", ANY, short(), "00 20 01 00 64", 100),
            (
                APPLE,
                "GS3104T-PRO 2.4G",
                "GANSS GS3104T Pro",
                long(24),
                "00 55 10 18 00 00 00 00 00 40 00 00 0c ac 05 4f 02 08 01 ff ff 06 00 01 00 02 4d 00",
                77,
            ),
            (
                FEFE,
                "AJAZZ AK820MAX",
                "AJAZZ AK820 Max Plus",
                long(24),
                "00 55 10 18 00 00 00 00 00 00 00 00 92 45 0c 44 80 49 01 00 00 66 01 04 10 02 63 00 00 05",
                99,
            ),
            (
                FEFE,
                "AULA F87ProV2D  Dongle",
                "AULA F87 Pro V2",
                long(24),
                "00 55 10 18 00 00 00 00 00 00 00 00 12 a6 38 11 27 66 01 00 00 66 01 00 00 02 30 00",
                48,
            ),
            (
                FEFE,
                "Langtu T87-2.4G",
                "LANGTU T87",
                long(24),
                "00 55 10 18 00 00 00 00 00 40 00 00 0c 45 0c 06 80 16 01 ff ff 09 00 03 00 02 1d 00",
                29,
            ),
        ] {
            let device = receiver(id, label, &[question, Input(vec![0, 0xfa, 0x03]), Input(hex(answer))]);
            assert!(supports(&device), "{label}");
            let reading = &read(&device)[0];
            assert_eq!((&*reading.name, reading.level, reading.power), (name, Some(level), Power::OnBattery));
        }
    }

    #[test]
    fn knows_when_the_cable_is_in() {
        for (level, cable, expected) in [
            (0x4d, 2, Some((77, Power::Charging))),
            (0x4d, 1, Some((77, Power::Charging))),
            (0x64, 1, Some((100, Power::Full))),
            (0x4d, 9, None),
            (0x65, 0, None),
            (0x00, 0, None),
        ] {
            let mut answer = hex("00 55 10 18 00 00 00 00 00");
            answer.extend([0; 17]);
            answer.extend([level, cable]);
            let reading = &read(&receiver(FEF9, "NUT75 2.4G", &[long(24), Input(answer), long(24), Silence]))[0];
            assert_eq!(reading.level.map(|l| (l, reading.power)), expected);
        }
    }

    #[test]
    fn asks_again_and_the_other_question() {
        let answer = Input([&[0, 0x55, 0x10, 0x18][..], &[0; 22], &[60, 0]].concat());
        let device = receiver(FEFE, "2.4G Dongle", &[short(), Silence, long(24), answer.clone()]);
        assert_eq!(read(&device)[0].level, Some(60));
        let device = receiver(FEFE, "X66 2.4G", &[short(), Silence, short(), Input(hex("00 20 01 00 3c"))]);
        assert_eq!(read(&device)[0].level, Some(60));
        let device = receiver(FEFE, "2.4G Dongle", &[short(), Silence, long(24), Silence, short(), Silence]);
        assert_eq!(read(&device)[0].level, None);
        assert_eq!(device.fake.unwrap().left(), 0);
        // This one says zero to the short one, and it may be off or not.
        let device = receiver(FEFE, "2.4G Dongle", &[short(), Input(hex("00 20 01 00 00")), long(24), answer.clone()]);
        assert_eq!(read(&device)[0].level, Some(60));
        let device = receiver(FEFC, "F87ProV2C", &[long(0), answer]);
        let reading = &read(&device)[0];
        assert_eq!((&*reading.name, reading.level, reading.certain), ("F87ProV2C", Some(60), false));
    }

    #[test]
    fn reads_the_modules_of_gsky() {
        for (label, number, name) in
            [("RSQ_20055_2.4G", 7, "Red Square Alumix TKL"), ("ONIONITE87_2.4G", 0, "Dark Project ALU87A Onionite")]
        {
            let question = Write(vec![number, 5, 1, 1, 0x0a, 7, 0x8b, 0]);
            let answer = |level| Input(vec![number, 5, 0xa1, 1, 0x0a, 7, 0x8b, 10, 5, level, 0x37]);
            let steps = [question.clone(), Input(vec![number, 5, 0xa1, 1, 0x0a, 7, 0x8a, 10, 5, 50]), answer(66)];
            let reading = &read(&receiver(GSKY, label, &steps))[0];
            assert_eq!((&*reading.name, reading.level), (name, Some(66)));
            assert_eq!(read(&receiver(GSKY, label, &[question.clone(), answer(103)]))[0].level, Some(100));
            assert_eq!(read(&receiver(GSKY, label, &[question.clone(), answer(200), question, Silence]))[0].level, None);
        }
    }

    #[test]
    fn reads_the_value_of_via() {
        // The question comes back, with a level of zero.
        let steps = [Write(hex("00 08 00 07 00")), Input(hex("00 08 00 07 00")), Input(hex("00 08 00 07 4c"))];
        let reading = &read(&receiver((0x36b0, 0x3002), "URX Core75 Wireless", &steps))[0];
        assert_eq!((&*reading.name, reading.level, reading.certain), ("URX Core75", Some(76), true));
    }

    #[test]
    fn only_names_that_are_known_to_answer() {
        for k in KEYBOARDS {
            assert!(supports(&receiver(k.id, k.label, &[])), "{}", k.label);
            assert_eq!(KEYBOARDS.iter().filter(|other| other.id == k.id && other.label == k.label).count(), 1);
        }
        for (id, label) in [
            (APPLE, ""),
            (APPLE, "2.4G Dongle"),
            (APPLE, "RS2(R)"),                    // its screen stops
            (APPLE, "VK99Pro Wireless Receiver"), // it wants to be "opened" first
            (FEFE, ""),
            (FEFE, "ERA75 2.4G WIRELESS"), // answers nothing
            (FEF9, ""),
            (GSKY, "RSQ_20060_2.4G"),
            ((0x36b0, 0x3002), "EVO75 2.4G"),           // the same number and it does not answer
            ((0x0c45, 0xfdfd), "AJAZZ AK820 PRO 2.4G"), // always zero
            ((0x320f, 0x504a), "GMMK 2"),
        ] {
            assert!(!supports(&receiver(id, label, &[])), "{label}");
        }
        assert!(!supports(&fake::device(0x0c45, 0xfefc, CAPS, &[])));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..receiver(FEFE, "X66 2.4G", &[]) }));
    }
}
