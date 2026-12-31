//! AULA, MCHOSE, LEOBOG, VGN, i-rocks and other keyboards whose receiver speaks with report 13.
//!
//! Reports of 20 bytes in both directions, on the collection FF02:0002:
//!
//! `13 | command | packets | index | length | data... | sum of all the bytes before`
//!
//! - 07, is the keyboard there? The receiver answers by itself: no radio, no wake-up.
//! - 05, which model? Six bytes. On MCHOSE's receivers this also opens the conversation.
//! - 4A, battery: the level and a state, where 10 is "on its cable" and 11 "on its cable and full".
//! - 0A is what the keyboard tells by itself: 05 and its battery, or 02 and whether it is there.
//!   Some never answer 4A, but tell their battery this way after they are asked for the model.
//!
//! **3554:FA09 needs care.** Most of these keyboards come with that receiver, and it has two
//! makers. The keyboards on the one that says "Compx" answer. Those on the one that says "CX"
//! (KZZI K98 and i75, iLovbee B87, Redragon K673 Pro) take almost any question badly: lights that
//! flash, a connection that drops, keys that repeat. So this receiver is asked for its maker, and
//! "CX" gets nothing else. Even the good ones may lose a key: see [`polite`](super::polite).
//!
//! Sources: bakiakyol/aula-f75-hub (docs/protocol.md), krisgfx9 and ferloom
//! Wireless-Device-Battery-Monitor (drivers/aula), HeyOkay/HaloBattery (#360, #937, #954),
//! evren-oct/vigil-watt (docs/hardware/brands/aula.md, mchose.md), qu1ncky/BatteryTray#16,
//! s0ng1v/Octans (#132, #235, #306), Renly1994/xiaotang-daozai#659 (the question 07) and the
//! model codes in MCHOSE's and LEOBOG's own programs.

use super::polite::{self, ANY, Answer};
use super::{Driver, id};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "aula", supports, read };

const REPORT: u8 = 0x13;
const MODEL: u8 = 0x05;
const ONLINE: u8 = 0x07;
const EVENT: u8 = 0x0a;
const BATTERY: u8 = 0x4a;

const SHARED: (u16, u16) = (0x3554, 0xfa09);
/// Apple's number, used by MCHOSE for the K87 and the K99.
const BORROWED: (u16, u16) = (0x05ac, 0x024f);
/// They say 50 all the time while the keyboard charges.
const STUCK_AT_50: &[(u16, u16)] = &[(0x41e4, 0x2004), MANY];
/// In a lot of brands. An iLovbee B98 says "on its cable" the wrong way round (vigil-watt), so
/// behind this one nobody is believed about the cable.
const MANY: (u16, u16) = (0x258a, 0x01bb);

struct Receiver {
    id: (u16, u16),
    name: &'static str,
    /// It is always one of these keyboards, and somebody has read one.
    sure: bool,
    /// The keyboard behind it can say its model.
    says_model: bool,
}

const fn receiver(vendor: u16, product: u16, name: &'static str, sure: bool, says_model: bool) -> Receiver {
    Receiver { id: (vendor, product), name, sure, says_model }
}

const RECEIVERS: &[Receiver] = &[
    receiver(SHARED.0, SHARED.1, ANY, false, true),
    receiver(BORROWED.0, BORROWED.1, "MCHOSE keyboard", false, true),
    receiver(0x41e4, 0x2001, "MCHOSE keyboard", true, true),
    receiver(0x41e4, 0x2004, "MCHOSE keyboard", true, true),
    receiver(0x3837, 0x201b, "MCHOSE G87 V2", true, true),
    receiver(0x391d, 0x2a01, "VGN N75 V2", false, false),
    receiver(0x391d, 0x2a02, "VGN V108", false, false),
    receiver(0x258a, 0x024f, "VGN V98 Pro V3", false, false),
    receiver(0x258a, 0x027f, "VGN V98 Pro V3", false, false),
    receiver(0x258a, 0x027b, "VGN V87 V2", false, false),
    receiver(MANY.0, MANY.1, ANY, false, false), // MCHOSE G98 Pro, iLovbee B75, Royal Kludge R87 Pro
    receiver(0x258a, 0x0233, ANY, false, false), // i-rocks K107R
];

/// The six bytes of the model.
const MODELS: &[([u8; 6], &str)] = &[
    ([3, 0, 0, 0, 0x00, 0xa4], "AULA F99"),
    ([3, 0, 0, 0, 0x01, 0x58], "AULA F99 Pro"),
    ([3, 0, 0, 0, 0x00, 0xcd], "AULA F75"),
    ([3, 0, 0, 0, 0x03, 0x1a], "Cyberlynx RX75 Pro"),
    ([3, 0, 0, 0, 0x00, 0x65], "LEOBOG A75"),
    ([3, 0, 0, 0, 0x01, 0x8d], "LEOBOG Hi86"),
    ([3, 0, 0, 0, 0x01, 0x21], "LEOBOG Hi98C Pro"),
    ([3, 0, 0, 0, 0x02, 0x12], "LINGBAO K98"),
    ([3, 0, 0, 0, 0x02, 0x1c], "MCHOSE G87"),
    ([10, 0, 0, 0, 0, 0x34], "MCHOSE G87 V2"),
    ([3, 0, 0, 0, 0x01, 0x15], "MCHOSE G75 Pro"),
    ([3, 0, 0, 0, 0x03, 0x35], "MCHOSE G75 Pro V2"),
    ([3, 0, 0, 0, 0x01, 0x32], "MCHOSE G98"),
    ([10, 0, 0, 0, 0, 0x03], "MCHOSE G98 Pro"),
    ([10, 0, 0, 0, 0, 0x18], "MCHOSE G98 V2"),
    ([3, 0, 0, 0, 0x01, 0x74], "MCHOSE GX87"),
    ([3, 0, 0, 0, 0x01, 0xed], "MCHOSE GX87 V2"),
    ([3, 0, 0, 0, 0x01, 0x35], "MCHOSE K87"),
    ([3, 0, 0, 0, 0x00, 0x77], "MCHOSE K99"),
    ([3, 0, 0, 0, 0x01, 0xdf], "MCHOSE K99 V2"),
    ([3, 0, 0, 0, 0x01, 0xc7], "MCHOSE KX75"),
    ([10, 0, 0, 0, 0, 0x2b], "MCHOSE UT98"),
    ([3, 0, 0, 0, 0x00, 0xd6], "MCHOSE X75"),
    ([3, 0, 0, 0, 0x01, 0xc6], "MCHOSE X75 V2"),
    ([10, 0, 0, 0, 0, 0x01], "MCHOSE Z75"),
    ([10, 0, 0, 0, 0, 0x09], "MCHOSE Z75S"),
    ([3, 0, 0, 0, 0x01, 0x62], "Redragon K707"),
    ([3, 0, 0, 0, 0x00, 0x6a], "Redragon Horus Pro"),
    ([3, 0, 0, 0, 0x03, 0xda], "Redragon Horus Pro V2"),
];

/// The question about the battery makes these flash, stop for half a second, repeat keys or lose
/// their connection.
const TOUCHY: &[[u8; 6]] = &[
    [3, 0, 0, 0, 0x00, 0x6e], // Royal Kludge R65 (ferloom#1151)
    [3, 0, 0, 0, 0x00, 0xba], // Redragon K673 Pro (HaloBattery#937)
    [3, 0, 0, 0, 0x01, 0x0a], // KZZI K98 (krisgfx9#5376, Octans#132)
    [3, 0, 0, 0, 0x01, 0x68], // KZZI i75 (Octans#235)
];

fn talks(c: &Collection) -> bool {
    c.caps.page == 0xff02 && c.caps.usage == 2 && (c.caps.input, c.caps.output, c.caps.feature) == (20, 20, 0)
}

fn known(device: &HidDevice) -> Option<&'static Receiver> {
    RECEIVERS.iter().find(|r| device.is(r.id.0, r.id.1))
}

fn supports(device: &HidDevice) -> bool {
    let right = match (device.vendor, device.product) {
        SHARED => device.label == "2.4G Wireless Receiver",
        // Next to other keyboards of Apple's number, only MCHOSE's have both of these there.
        BORROWED => {
            let mailbox = |c: &Collection| c.caps.page == 0xff04 && c.caps.usage == 2 && c.caps.feature == 8;
            device.has(|c| c.interface == Some(1) && talks(c)) && device.has(|c| c.interface == Some(1) && mailbox(c))
        }
        _ => known(device).is_some(),
    };
    right && device.bus == Bus::Usb && device.has(talks)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(receiver) = known(device) else { return Vec::new() };
    let mut blank = Reading::new(id(device), receiver.name, Kind::Keyboard);
    if !receiver.sure {
        blank = blank.unsure();
    }
    polite::read(device, polite::USUAL, blank.clone(), |last| ask(device, receiver, blank, last))
}

fn ask(device: &HidDevice, receiver: &Receiver, blank: Reading, last: Option<&Reading>) -> Answer {
    if receiver.id == SHARED {
        // Every time: another receiver may be in the same place now.
        match device.maker() {
            Some(maker) if maker.eq_ignore_ascii_case("Compx") => {}
            Some(_) => return Answer::LeaveAlone,
            None => return Answer::Mute,
        }
    }
    let Some(mut port) = device.open(Access::Talk, talks) else { return Answer::Off };
    let port = &mut *port;
    // Only here is it known that the receiver answers this one without the keyboard.
    let on = receiver.id == SHARED
        && match question(port, ONLINE, 100, online) {
            Some(false) => return Answer::Off,
            answer => answer.is_some(),
        };
    let before = last.and_then(|r| r.level);
    let mut name = last.map_or(blank.name.clone(), |r| r.name.clone());
    // The first time, and on MCHOSE's receivers also after it was off, to open the conversation.
    let first = last.is_none() || before.is_none() && receiver.id != SHARED;
    if receiver.says_model && first {
        let model = question(port, MODEL, 300, model);
        if model.is_some_and(|m| TOUCHY.contains(&m)) {
            return Answer::LeaveAlone;
        }
        if let Some((_, known)) = MODELS.iter().find(|(code, _)| Some(*code) == model) {
            name = known.to_string();
        }
    }
    let mut said = question(port, BATTERY, 500, battery);
    if said.is_none() && receiver.says_model && !first {
        said = question(port, MODEL, 300, battery);
    }
    match said {
        Some(Said::Level(mut level, mut power)) => {
            if power == Power::Charging && level == 50 && STUCK_AT_50.contains(&receiver.id) {
                let Some(before) = before else { return Answer::Off };
                level = before;
            }
            if receiver.id == MANY {
                power = Power::OnBattery;
            }
            // Several say 100 as soon as the cable is in.
            if power == Power::Charging {
                level = level.min(99);
            }
            Answer::Is(Reading { name, ..blank }.level(level).power(power))
        }
        Some(Said::Gone) => Answer::Off,
        None if on => Answer::Mute,
        None => Answer::Silence,
    }
}

/// Ask and wait. What came before the question counts too: the keyboard may have told it by itself.
fn question<T>(port: &mut dyn Port, command: u8, milliseconds: u64, accept: fn(u8, &[u8]) -> Option<T>) -> Option<T> {
    let mut report = [0; 20];
    report[..3].copy_from_slice(&[REPORT, command, 1]);
    report[19] = sum(&report[..19]);
    if !port.write(&report) {
        return None;
    }
    hid::wait_for(port, Duration::from_millis(milliseconds), &mut |r| data(r).and_then(|(command, data)| accept(command, data)))
}

fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, byte| sum.wrapping_add(*byte))
}

/// Command and data of a complete report. In an error byte 2 is not 1.
fn data(report: &[u8]) -> Option<(u8, &[u8])> {
    let [REPORT, command, 1, 0, length, rest @ .., check] = report else { return None };
    let command = command & 0x7f;
    // MCHOSE's program does not look at the sum of the battery, because some keyboards leave it at 0.
    let right = sum(&report[..report.len() - 1]) == *check || (*check == 0 && command == BATTERY);
    let data = rest.get(..usize::from(length & 0x0f))?;
    (right && report.len() == 20).then_some((command, data))
}

fn online(command: u8, data: &[u8]) -> Option<bool> {
    match (command, data) {
        (ONLINE, [on, ..]) | (EVENT, [2, on, ..]) => Some(*on != 0),
        _ => None,
    }
}

fn model(command: u8, data: &[u8]) -> Option<[u8; 6]> {
    data.first_chunk().copied().filter(|_| command == MODEL)
}

enum Said {
    Level(u8, Power),
    Gone,
}

fn battery(command: u8, data: &[u8]) -> Option<Said> {
    match (command, data) {
        (BATTERY, [level @ 1..=100, state, ..]) | (EVENT, [5, level @ 1..=100, state, ..]) => {
            let power = match state {
                0x11 if *level >= 99 => Power::Full,
                state if state & 0xf0 == 0x10 => Power::Charging,
                _ => Power::OnBattery,
            };
            Some(Said::Level(*level, power))
        }
        (EVENT, [2, 0, ..]) => Some(Said::Gone),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*, fake::hex};

    const CAPS: Caps = Caps { page: 0xff02, usage: 2, input: 20, output: 20, feature: 0 };
    const MAILBOX: Caps = Caps { page: 0xff04, usage: 2, input: 0, output: 0, feature: 8 };

    const ASK_ONLINE: &str = "13 07 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 1b";
    const ASK_MODEL: &str = "13 05 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 19";
    const ASK_BATTERY: &str = "13 4a 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 5e";
    const IS_ON: &str = "13 07 01 00 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00 1d";
    const IS_OFF: &str = "13 07 01 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 1c";
    const F99_PRO: &str = "13 05 01 00 0a 03 00 00 00 01 58 01 00 00 00 00 00 00 00 80";
    const AT_68: &str = "13 4a 01 00 02 44 01 00 00 00 00 00 00 00 00 00 00 00 00 a5";

    fn keyboard(vendor: u16, product: u16, steps: &[Step]) -> HidDevice {
        let mut device = fake::device_with(vendor, product, &[MAILBOX, CAPS], steps);
        device.label = "2.4G Wireless Receiver".into();
        device.collections.iter_mut().for_each(|c| c.interface = Some(1));
        device
    }

    fn shared(steps: &[Step]) -> HidDevice {
        keyboard(SHARED.0, SHARED.1, steps)
    }

    /// With zero, it was off the last time.
    fn ask_again(device: &HidDevice, level: u8) -> Answer {
        let blank = Reading::new(id(device), "2.4G", Kind::Keyboard);
        let last = Reading { name: "Known".into(), level: (level > 0).then_some(level), ..blank.clone() };
        ask(device, known(device).unwrap(), blank, Some(&last))
    }

    /// The questions and answers of LEOBOG's Hi98C Pro (xiaotang-daozai#659), with the model of an AULA F99 Pro (vigil-watt).
    #[test]
    fn a_real_conversation() {
        let device = shared(&[
            Maker("CompX"),
            Write(hex(ASK_ONLINE)),
            Input(hex(IS_ON)),
            Write(hex(ASK_MODEL)),
            Input(hex(F99_PRO)),
            Write(hex(ASK_BATTERY)),
            Input(hex(AT_68)),
        ]);
        let reading = &read(&device)[0];
        assert_eq!((&*reading.name, reading.level, reading.power), ("AULA F99 Pro", Some(68), Power::OnBattery));
        // After that, only what is needed.
        let steps = [Maker("CompX"), Write(hex(ASK_ONLINE)), Input(hex(IS_ON)), Write(hex(ASK_BATTERY)), Input(hex(AT_68))];
        let device = shared(&steps);
        assert!(matches!(ask_again(&device, 69), Answer::Is(r) if r.level == Some(68) && r.name == "Known"));
        assert_eq!(device.fake.unwrap().left(), 0);
    }

    #[test]
    fn after_it_was_off() {
        let steps = [Maker("Compx"), Write(hex(ASK_ONLINE)), Input(hex(IS_ON)), Write(hex(ASK_BATTERY)), Input(hex(AT_68))];
        assert!(matches!(ask_again(&shared(&steps), 0), Answer::Is(r) if r.level == Some(68) && r.name == "Known"));
        // MCHOSE's own receivers say nothing until they are asked for the model.
        let g87 = "13 05 01 00 0a 03 00 00 00 02 1c 01 00 00 00 00 00 00 00 45";
        let steps = [Write(hex(ASK_MODEL)), Input(hex(g87)), Write(hex(ASK_BATTERY)), Input(hex(AT_68))];
        assert!(matches!(ask_again(&keyboard(0x41e4, 0x2001, &steps), 0), Answer::Is(r) if r.name == "MCHOSE G87"));
    }

    #[test]
    fn one_that_sleeps_gets_no_question_by_radio() {
        let device = shared(&[Maker("Compx"), Write(hex(ASK_ONLINE)), Input(hex(IS_OFF))]);
        let reading = &read(&device)[0];
        assert_eq!((reading.level, reading.certain), (None, false));
    }

    #[test]
    fn the_receivers_of_the_other_maker_are_left_alone() {
        // Anything that is sent makes these tests fail.
        let mut device = shared(&[Maker("CX")]);
        device.place = 1;
        assert_eq!(read(&device)[0].level, None);
        assert_eq!(read(&device)[0].level, None);
        assert!(matches!(ask(&shared(&[]), &RECEIVERS[0], Reading::new("".into(), "", Kind::Keyboard), None), Answer::Mute));
    }

    #[test]
    fn touchy_models_get_one_question_in_their_life() {
        for model in [
            "13 05 01 00 0a 03 00 00 00 00 6e 01 00 00 00 00 00 00 00 95",
            "13 05 01 00 0a 03 00 00 00 00 ba 00 00 10 00 00 00 00 00 f0",
        ] {
            let mut device =
                shared(&[Maker("Compx"), Write(hex(ASK_ONLINE)), Input(hex(IS_ON)), Write(hex(ASK_MODEL)), Input(hex(model))]);
            device.place = u32::from(hex(model)[10]);
            assert_eq!(read(&device)[0].level, None);
            assert_eq!(read(&device)[0].level, None);
        }
    }

    /// Reports of real keyboards.
    #[test]
    fn understands_what_keyboards_say() {
        for (report, level, power) in [
            // Answers: MCHOSE G75 Pro, G87 and G75 Pro V2, AULA F87 Pro, Redragon K707, VGN V98 Pro V3, Monka MK6075Pro, AUSDOM HOLA.
            ("13 4a 01 00 02 2f 01 00 00 00 00 00 00 00 00 00 00 00 00 90", 47, Power::OnBattery),
            ("13 4a 01 00 02 42 01 00 00 00 00 00 00 00 00 00 00 00 00 a3", 66, Power::OnBattery),
            ("13 4a 01 00 02 55 01 00 00 00 00 00 00 00 00 00 00 00 00 b6", 85, Power::OnBattery),
            ("13 4a 01 00 02 52 10 00 00 00 00 00 00 00 00 00 00 00 00 c2", 82, Power::Charging),
            ("13 4a 01 00 02 63 00 00 00 00 00 00 00 00 00 00 00 00 00 c3", 99, Power::OnBattery),
            ("13 4a 01 00 02 63 10 00 00 00 00 00 00 00 00 00 00 00 00 d3", 99, Power::Charging),
            ("13 4a 01 00 02 64 11 00 00 00 00 00 00 00 00 00 00 00 00 d5", 100, Power::Full),
            ("13 4a 01 00 02 64 01 00 00 00 00 00 00 00 00 00 00 00 00 c5", 100, Power::OnBattery),
            // Without a sum, as MCHOSE's program allows.
            ("13 ca 01 00 02 2f 01 00 00 00 00 00 00 00 00 00 00 00 00 00", 47, Power::OnBattery),
            // Told by the keyboard: AULA F99, F99 Pro and Redragon K673 Pro.
            ("13 0a 01 00 04 05 49 01 00 00 00 00 00 00 00 00 00 00 00 71", 73, Power::OnBattery),
            ("13 0a 01 00 04 05 50 10 00 00 00 00 00 00 00 00 00 00 00 87", 80, Power::Charging),
            ("13 0a 01 00 04 05 64 11 00 00 00 00 00 00 00 00 00 00 00 9c", 100, Power::Full),
        ] {
            let said = data(&hex(report)).and_then(|(command, data)| battery(command, data));
            assert!(matches!(said, Some(Said::Level(l, p)) if (l, p) == (level, power)), "{report}");
        }
        for report in [
            ASK_BATTERY,
            F99_PRO,
            IS_ON,
            "13 0a 01 00 04 02 01 00 00 00 00 00 00 00 00 00 00 00 00 25", // it is there: not a level of 1 %
            "13 4a 01 00 02 00 01 00 00 00 00 00 00 00 00 00 00 00 00 61", // zero
            "13 4a 01 00 02 65 01 00 00 00 00 00 00 00 00 00 00 00 00 c6", // 101
            "13 4a 81 00 02 44 01 00 00 00 00 00 00 00 00 00 00 00 00 25", // an error
            "13 4a 01 00 02 44 01 00 00 00 00 00 00 00 00 00 00 00 00 a6", // wrong sum
            "13 0a 01 00 04 05 49 01 00 00 00 00 00 00 00 00 00 00 00 00", // no sum
            "13 4a 01 00 02 44",
            "13",
        ] {
            assert!(data(&hex(report)).and_then(|(command, data)| battery(command, data)).is_none(), "{report}");
        }
        let gone = hex("13 0a 01 00 04 02 00 00 00 00 00 00 00 00 00 00 00 00 00 24");
        assert!(matches!(data(&gone).and_then(|(command, data)| battery(command, data)), Some(Said::Gone)));
    }

    /// An F99 that never answers the question about the battery: it tells its level after the one about the model.
    #[test]
    fn some_only_tell_their_level_by_themselves() {
        let model = "13 05 01 00 0a 03 00 00 00 00 a4 01 00 00 00 00 00 00 00 cb";
        let told = "13 0a 01 00 04 05 49 01 00 00 00 00 00 00 00 00 00 00 00 71";
        let device = shared(&[
            Maker("Compx"),
            Write(hex(ASK_ONLINE)),
            Silence,
            Write(hex(ASK_MODEL)),
            Input(hex(model)),
            Write(hex(ASK_BATTERY)),
            Input(hex(told)),
        ]);
        let reading = &read(&device)[0];
        assert_eq!((&*reading.name, reading.level), ("AULA F99", Some(73)));
        let device = shared(&[
            Maker("Compx"),
            Write(hex(ASK_ONLINE)),
            Input(hex(IS_ON)),
            Write(hex(ASK_BATTERY)),
            Silence,
            Write(hex(ASK_MODEL)),
            Input(hex(model)),
            Input(hex(told)),
        ]);
        assert!(matches!(ask_again(&device, 74), Answer::Is(r) if r.level == Some(73)));
    }

    #[test]
    fn silence_means_different_things() {
        let on = [Maker("Compx"), Write(hex(ASK_ONLINE)), Input(hex(IS_ON))];
        let silent = [Write(hex(ASK_BATTERY)), Silence, Write(hex(ASK_MODEL)), Silence];
        assert!(matches!(ask_again(&shared(&[&on[..], &silent].concat()), 50), Answer::Mute));
        assert!(matches!(ask_again(&shared(&[Maker("CX")]), 50), Answer::LeaveAlone));
        assert!(matches!(ask_again(&keyboard(0x41e4, 0x2001, &silent), 50), Answer::Silence));
        assert!(matches!(ask_again(&keyboard(0x258a, 0x0233, &silent[..2]), 50), Answer::Silence));
    }

    #[test]
    fn levels_that_cannot_be_trusted_while_charging() {
        let at_50 = [Write(hex(ASK_BATTERY)), Input(hex("13 4a 01 00 02 32 10 00 00 00 00 00 00 00 00 00 00 00 00 a2"))];
        assert!(
            matches!(ask_again(&keyboard(0x41e4, 0x2004, &at_50), 31), Answer::Is(r) if (r.level, r.power) == (Some(31), Power::Charging))
        );
        assert!(matches!(ask_again(&keyboard(0x41e4, 0x2001, &at_50), 31), Answer::Is(r) if r.level == Some(50)));
        let device = keyboard(0x258a, 0x01bb, &at_50);
        assert_eq!(read(&device)[0].level, None);
        // It says 100 with the cable in, but it is not full.
        let at_100 = [Write(hex(ASK_BATTERY)), Input(hex("13 4a 01 00 02 64 10 00 00 00 00 00 00 00 00 00 00 00 00 d4"))];
        let reading = &read(&keyboard(0x258a, 0x0233, &at_100))[0];
        assert_eq!((reading.level, reading.power), (Some(99), Power::Charging));
        // An iLovbee B98 on battery.
        let at_75 = [Write(hex(ASK_BATTERY)), Input(hex("13 0a 01 00 04 05 4b 10 00 00 00 00 00 00 00 00 00 00 00 82"))];
        let reading = &read(&keyboard(0x258a, 0x01bb, &at_75))[0];
        assert_eq!((reading.level, reading.power), (Some(75), Power::OnBattery));
    }

    #[test]
    fn asks_only_the_right_devices() {
        for r in RECEIVERS {
            assert!(supports(&keyboard(r.id.0, r.id.1, &[])));
            assert_eq!(RECEIVERS.iter().filter(|other| other.id == r.id).count(), 1);
        }
        for (code, name) in MODELS {
            assert_eq!(MODELS.iter().filter(|(c, n)| c == code || n == name).count(), 1, "{name}");
        }
        // Another keyboard with the shared numbers.
        let mut device = shared(&[]);
        device.label = "2.4".into();
        assert!(!supports(&device));
        let mut device = keyboard(BORROWED.0, BORROWED.1, &[]);
        device.collections.remove(0);
        assert!(!supports(&device));
        // The 17 bytes of the receivers of mice, the cable of these keyboards, a wired one and bluetooth.
        assert!(!supports(&fake::device(0x258a, 0x01bb, Caps { input: 17, output: 17, ..CAPS }, &[])));
        assert!(!supports(&keyboard(0x258a, 0x010c, &[])));
        assert!(!supports(&keyboard(0x320f, 0x504a, &[])));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..shared(&[]) }));
    }
}
