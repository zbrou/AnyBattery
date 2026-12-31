//! Mice made by the factory behind the "DriverCore" web configurators: WLmouse, LAMZU since the
//! Maya X, G-Wolves, Attack Shark R5 Ultra, R6 and R8, Arbiter Studio Akitsu, Hitscan Hyperlight,
//! MCHOSE A5, Pwnage and others. Also Glorious, that has its own module.
//!
//! The question is written in a feature report of 64 bytes without number, and the answer is read
//! from the same place some tenths of a second later. Until then the question itself is there.
//!
//! ```text
//! byte 1 state   byte 3 who is asked   byte 4 data length   byte 5 page   byte 6 command
//! ```
//!
//! Command 0x83 of page 0 gives two bytes: whether it is charging and the percentage. The state
//! is A1 when there is an answer. The others say that the mouse is asleep, waking up or far away,
//! and none of them comes with a level that can be trusted.
//!
//! Sources: [BatteryTray](https://github.com/qu1ncky/BatteryTray) (`compx_page.rs`),
//! [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol) (`src/compx`, `captures`),
//! [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) (`lamzu.cpp`,
//! `wlmouse.cpp`, `glorious.cpp`, `autodetect.cpp`) and
//! [HaloBattery](https://github.com/HeyOkay/HaloBattery) (issues 603, 720 and 766).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Caps, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::Duration;

/// No other platform has a collection like this one, so any mouse that shows it is asked.
pub const DRIVER: Driver = Driver { name: "drivercore", supports: |d| d.has(control) && mice::is_mouse(d), read };

const G_WOLVES: u16 = 0x33e4;
const DONE: u8 = 0xa1;
const NO_MOUSE: u8 = 0xa4;
const PAUSE: Duration = Duration::from_millis(70);
const LOOKS: usize = 6;

/// Who answers. A mouse on its cable is also asked as the mouse, except the ones of [`ALONE`].
#[derive(Clone, Copy)]
pub enum To {
    Itself = 0,
    Receiver = 1,
    Mouse = 2,
}

#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x36a7_a883, 0x36a7_a884, "WLmouse Beast X"),
    mouse(0x36a7_a870, 0x36a7_a871, "WLmouse Beast X Pro"),
    mouse(0x36a7_a885, 0x36a7_a886, "WLmouse Beast X Mini"),
    mouse(0x36a7_a868, 0x36a7_a869, "WLmouse Beast X Mini Pro"),
    mouse(0x36a7_a880, 0x36a7_a881, "WLmouse Beast X Max"),
    mouse(0x36a7_a856, 0x36a7_a857, "WLmouse Beast X V2"),
    mouse(0x36a7_a860, 0x36a7_a861, "WLmouse Beast G"),
    mouse(0x36a7_a866, 0x36a7_a867, "WLmouse Beast Miao"),
    mouse(0x36a7_a863, 0x36a7_a864, "WLmouse Huan / Huan M"),
    mouse(0x36a7_a863, 0x36a7_a859, "WLmouse Huan / Huan M"),
    mouse(0x36a7_a872, 0x36a7_a873, "WLmouse Strider"),
    mouse(0x36a7_a874, 0x36a7_a875, "WLmouse Ying"),
    mouse(0x36a7_a878, 0x36a7_a879, "WLmouse Sword X"),
    mouse(0x373e_001d, 0x373e_001c, "LAMZU Maya X"),
    mouse(0x373e_001e, 0x373e_001c, "LAMZU Maya X"),
    mouse(0x37b0_003b, 0x37b0_003a, "LAMZU Maya X"),
    mouse(0x373e_0016, 0x37b0_001f, "LAMZU Maya X V2"),
    mouse(0,           0x37b0_0044, "LAMZU Maya X V2"),
    mouse(0x37b0_0013, 0x37b0_0011, "LAMZU Maya"),
    mouse(0x37b0_0015, 0x37b0_0011, "LAMZU Maya"),
    mouse(0,           0x37b0_003c, "LAMZU Maya"),
    mouse(0,           0x37b0_0050, "LAMZU Maya"),
    mouse(0,           0x37b0_002c, "LAMZU Maya M"),
    mouse(0,           0x37b0_0052, "LAMZU Maya M"),
    mouse(0x37b0_000b, 0x37b0_0005, "LAMZU Tachi"),
    mouse(0x37b0_000c, 0x37b0_0005, "LAMZU Tachi"),
    mouse(0x37b0_001e, 0x37b0_001c, "LAMZU Tachi Lite"),
    mouse(0x37b0_000f, 0x37b0_0009, "LAMZU Inca"),
    mouse(0x37b0_0010, 0x37b0_0009, "LAMZU Inca"),
    mouse(0,           0x37b0_005a, "LAMZU Inca V2"),
    mouse(0x37b0_000d, 0x37b0_0007, "LAMZU Paro"),
    mouse(0x37b0_000e, 0x37b0_0007, "LAMZU Paro"),
    mouse(0x37b0_0019, 0x37b0_0017, "LAMZU Thorn"),
    mouse(0x37b0_001b, 0x37b0_0017, "LAMZU Thorn"),
    mouse(0x37b0_0023, 0x37b0_0021, "LAMZU Thorn V2"),
    mouse(0x37b0_0032, 0x37b0_0030, "LAMZU Thorn V2"),
    mouse(0,           0x37b0_0040, "LAMZU Thorn V2"),
    mouse(0x37b0_0027, 0x37b0_0025, "LAMZU Atlantis OG Champion"),
    mouse(0x37b0_002b, 0x37b0_0028, "LAMZU Atlantis Mini"),
    mouse(0x37b0_002a, 0x37b0_0028, "LAMZU Atlantis Mini"),
    mouse(0,           0x37b0_0042, "LAMZU Orcus"),
    mouse(0,           0x37b0_0056, "LAMZU Orcus V2"),
    mouse(0x37b0_0054, 0x37b0_0046, "LAMZU Mini"),
    mouse(0x373e_0047, 0x373e_0046, "Attack Shark R5 Ultra"),
    mouse(0x373e_0022, 0x373e_0021, "Attack Shark R6"),
    mouse(0x373e_003b, 0x373e_003a, "Attack Shark R8"),
    mouse(0x373e_000a, 0x373e_0009, "Arbiter Studio Akitsu"),
    mouse(0x373e_0039, 0x373e_0038, "Arbiter Studio Akitsu 3950"),
    mouse(0x373e_0067, 0x373e_0066, "Arbiter Studio Akitsu Medium 3950"),
    mouse(0x373e_006b, 0x373e_006a, "CRDRAKO KO-ONE"),
    mouse(0x373e_0033, 0x373e_0032, "LunaFury LUNA33"),
    mouse(0x373e_0084, 0x373e_0054, "LunaFury TYPE33"),
    mouse(0x2023_f013, 0x2023_f019, "MCHOSE A5 Pro / Pro Max"),
    mouse(0x2023_f015, 0x2023_f017, "MCHOSE A5 Pro / Pro Max"),
    mouse(0x3770_0300, 0x3770_0136, "Hitscan Hyperlight"),
    mouse(0x3770_0300, 0x3770_0194, "Hitscan Hyperlight"),
    mouse(0x33e4_3817, 0,           "G-Wolves wireless mouse"), // it comes with any of the next four
    mouse(0,           0x33e4_3808, "G-Wolves HTM Plus"),
    mouse(0x33e4_6817, 0x33e4_6808, "G-Wolves HSK Pro 2.0"),
    mouse(0x33e4_5617, 0x33e4_5608, "G-Wolves HTXU"),
    mouse(0x33e4_3617, 0x33e4_3608, "G-Wolves Fenrir Pro"),
    mouse(0x33e4_3517, 0x33e4_3508, "G-Wolves Fenrir"),
    mouse(0x33e4_3717, 0x33e4_3708, "G-Wolves Fenrir Max"),
    mouse(0x33e4_3917, 0x33e4_3908, "G-Wolves VUK"),
    mouse(0x33e4_2717, 0x33e4_2708, "G-Wolves HTX Mini"),
    mouse(0x33e4_5717, 0x33e4_5708, "G-Wolves HTX"),
    mouse(0x33e4_5707, 0x33e4_5708, "G-Wolves HTX"),
    mouse(0x33e4_5703, 0x33e4_5704, "G-Wolves HTX ACE"),
    mouse(0x33e4_5417, 0x33e4_5408, "G-Wolves HTS Plus"),
    mouse(0x33e4_5407, 0x33e4_5408, "G-Wolves HTS Plus"),
    mouse(0x33e4_5403, 0x33e4_5404, "G-Wolves HTS Plus ACE"),
    mouse(0x33e4_5317, 0x33e4_5308, "G-Wolves HTS Ultra"),
    mouse(0x33e4_5817, 0x33e4_5808, "G-Wolves HSK Pro"),
    mouse(0x33e4_5807, 0x33e4_5808, "G-Wolves HSK Pro"),
    mouse(0x33e4_5803, 0x33e4_5804, "G-Wolves HSK Pro ACE"),
    mouse(0x33e4_5917, 0x33e4_5908, "G-Wolves HSK Plus"),
    mouse(0x33e4_5907, 0x33e4_5908, "G-Wolves HSK Plus"),
    mouse(0x33e4_5903, 0x33e4_5904, "G-Wolves HSK Plus ACE"),
    mouse(0x33e4_7203, 0x33e4_7204, "G-Wolves HSK Lite"),
    mouse(0x33e4_7713, 0x33e4_7704, "G-Wolves HTR"),
    mouse(0x33e4_7717, 0x33e4_7708, "G-Wolves HTR Pro"),
    mouse(0x33e4_7913, 0x33e4_7904, "G-Wolves HT-S2"),
    mouse(0x33e4_7917, 0x33e4_7908, "G-Wolves HT-S2 Pro"),
];

/// G-Wolves changed the question in its last models. The rest of the brand uses the old one.
const NEW_G_WOLVES: &[u16] = &[0x3817, 0x3808, 0x6817, 0x6808, 0x5617, 0x5608, 0x3617, 0x3608];

/// Mice that on their cable only answer when they are not asked through a receiver.
const ALONE: &[u32] = &[0x373e_006a, 0x373e_0032, 0x373e_0054];

/// Receivers of several mice that can say which one they have.
const ASK_WHOSE: &[u32] = &[0x37b0_0001, 0x37b0_0003, 0x36a7_a882];

const BRANDS: &[(u16, &str)] =
    &[(0x37b0, "LAMZU"), (0x36a7, "WLmouse"), (0x3770, "Hitscan"), (G_WOLVES, "G-Wolves"), (0x3662, "Pwnage")];

fn control(c: &Collection) -> bool {
    c.caps == Caps { page: 0xffff, usage: 0x0000, input: 0, output: 0, feature: 65 }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let brand = BRANDS.iter().find(|(vendor, _)| *vendor == device.vendor).map_or("", |(_, brand)| *brand);
    let known = mice::known(MICE, device);
    let old = known.is_some() && device.vendor == G_WOLVES && !NEW_G_WOLVES.contains(&device.product);
    let mut reading = known.unwrap_or_else(|| mice::unknown(device, brand));
    let Some(mut port) = device.open(Access::Features, control) else { return vec![reading] };
    let number = mice::number(device);
    let found = if old {
        old_battery(&mut *port, reading.wired)
    } else {
        battery(&mut *port, if ALONE.contains(&number) { To::Itself } else { To::Mouse })
    };
    if ASK_WHOSE.contains(&number) {
        reading = mice::remembered(reading, whose(&mut *port).and_then(|number| mice::paired(MICE, number)));
    }
    match found {
        Some((level, power)) => vec![reading.level(level).power(power)],
        None => vec![reading],
    }
}

/// The level of a mouse, for every brand that uses this question.
pub fn battery(port: &mut dyn Port, to: To) -> Option<(u8, Power)> {
    ask(port, &[0, 0, 0, to as u8, 2, 0x00, 0x83], |r| match r {
        [0, state, _, _, 2..=64, 0x00, 0x83, charging, level, ..] => Some((*state, *charging, *level)),
        _ => None,
    })
}

/// The same with the question of the older G-Wolves mice.
fn old_battery(port: &mut dyn Port, wired: bool) -> Option<(u8, Power)> {
    ask(port, &[0, 0, 2, 0x8f, !wired as u8], |r| match r {
        [0, state, 2, 0x8f, _, charging, level, ..] => Some((*state, *charging, *level)),
        _ => None,
    })
}

/// Finds state, charge and level in an answer.
type Parts = fn(&[u8]) -> Option<(u8, u8, u8)>;

/// Ask twice at most: the first time may only wake the mouse up.
fn ask(port: &mut dyn Port, request: &[u8], parts: Parts) -> Option<(u8, Power)> {
    let answer = |r: &[u8]| match parts(r)? {
        (DONE, 0 | 2, 0) => None, // written before the mouse has answered, or in place of one that is off
        (DONE, 2, level @ 0..=100) => Some(Some((level, Power::Full))),
        (DONE, charging, level @ 0..=100) => Some(Some((level, mice::power(charging == 1, level)))),
        (NO_MOUSE, ..) => Some(None),
        _ => None,
    };
    (0..2).find_map(|_| hid::ask_by_feature(port, request, PAUSE, LOOKS, answer).flatten())
}

/// The number that the mouse of a receiver has on its cable.
fn whose(port: &mut dyn Port) -> Option<u32> {
    let request = [0, 0, 0, To::Receiver as u8, 6, 0x00, 0x8b, 2];
    hid::ask_by_feature(port, &request, PAUSE, 3, |r| match r {
        [0, DONE, _, _, 6..=64, 0x00, 0x8b, _, _, a, b, c, d, ..] => Some(u32::from_be_bytes([*a, *b, *c, *d])),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};

    const CONTROL: Caps = Caps { page: 0xffff, usage: 0x0000, input: 0, output: 0, feature: 65 };
    const POINTER: Caps = Caps { page: 0x0001, usage: 0x0002, input: 9, output: 0, feature: 0 };
    const QUESTION: &str = "00 00 00 02 02 00 83";
    const WHOSE: &str = "00 00 00 01 06 00 8b 02";

    fn asked(text: &str) -> fake::Step {
        SetFeature(hex(text))
    }

    fn there_is(text: &str) -> fake::Step {
        Feature(hex(text))
    }

    fn read_one(vendor: u16, product: u16, label: &str, steps: &[fake::Step]) -> Reading {
        let device = HidDevice { label: label.into(), ..fake::device_with(vendor, product, &[POINTER, CONTROL], steps) };
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// WLmouse Sword X and Beast X Max, an Akitsu, and a LAMZU Inca on its cable.
    #[test]
    fn reads_real_mice() {
        for (vendor, product, answer, level, power) in [
            (0x36a7, 0xa878, "00 a1 00 02 02 00 83 00 2b", 43, Power::OnBattery),
            (0x36a7, 0xa880, "00 a1 00 02 02 00 83 00 57", 87, Power::OnBattery),
            (0x373e, 0x0067, "00 a1 00 02 02 00 83 00 64", 100, Power::OnBattery),
            (0x37b0, 0x0009, "00 a1 00 02 02 00 83 01 2a", 42, Power::Charging),
            (0x37b0, 0x0009, "00 a1 00 02 02 00 83 01 64", 100, Power::Full),
        ] {
            let steps = [asked(QUESTION), there_is(QUESTION), there_is(answer)];
            let reading = read_one(vendor, product, "", &steps);
            assert_eq!((reading.level, reading.power, reading.certain), (Some(level), power, true));
        }
    }

    #[test]
    fn a_mouse_that_wakes_up_answers_the_second_time() {
        let mut steps = vec![asked(QUESTION)];
        steps.extend((0..LOOKS).map(|_| there_is("00 a0 00 02 02 00 83")));
        steps.extend([asked(QUESTION), there_is("00 a3 00 02 02 00 83"), there_is("00 a1 00 02 02 00 83 00 00")]);
        steps.push(there_is("00 a1 00 02 02 00 83 00 38"));
        assert_eq!(read_one(0x36a7, 0xa883, "", &steps).level, Some(56));
    }

    #[test]
    fn a_mouse_that_is_off_has_no_level() {
        let lost = there_is("00 a4 00 02 02 00 83 00 48");
        let reading = read_one(0x373e, 0x0047, "R5 Ultra Mouse 2.4G", &[asked(QUESTION), lost.clone(), asked(QUESTION), lost]);
        assert_eq!((reading.level, reading.name.as_str()), (None, "Attack Shark R5 Ultra"));
    }

    #[test]
    fn answers_for_others_are_ignored() {
        let steps = [
            asked(QUESTION),
            there_is("00 a1 00 02 06 00 81 00 00 07 02 00 66"), // the version of the firmware
            there_is("00 a1 00 02 08 02 00 01 ff"),             // the lights, set by another program
            there_is("00 a2 00 02 02 00 83 00 50"),             // it did not understand
            there_is("00 a1 00 02 02 00 83 00 ff"),             // it does not know
            there_is("00 a1 00 02 01 00 83 00 40"),             // half an answer
            there_is("00 a1 00 02 02 00 83 00 59"),
        ];
        assert_eq!(read_one(0x36a7, 0xa870, "", &steps).level, Some(89));
    }

    #[test]
    fn some_are_asked_in_another_way() {
        // A CRDRAKO on its cable.
        let steps = [asked("00 00 00 00 02 00 83"), there_is("00 a1 00 00 02 00 83 01 60")];
        let reading = read_one(0x373e, 0x006a, "", &steps);
        assert_eq!((reading.level, reading.id.as_str(), reading.wired), (Some(96), "373e:006b", true));
        // Old G-Wolves, by the receiver and by the cable.
        let steps = [asked("00 00 02 8f 01"), there_is("00 00 02 8f 01"), there_is("00 a1 02 8f 01 00 4c")];
        assert_eq!(read_one(0x33e4, 0x5317, "", &steps).level, Some(76));
        let steps = [asked("00 00 02 8f 00"), there_is("00 a1 02 8f 00 01 4c")];
        assert_eq!(read_one(0x33e4, 0x5308, "", &steps).power, Power::Charging);
    }

    #[test]
    fn a_shared_receiver_says_which_mouse_it_has() {
        let whose = asked(WHOSE);
        let level = there_is("00 a1 00 02 02 00 83 00 34");
        let paro = [asked(QUESTION), level.clone(), whose.clone(), there_is("00 a1 00 01 06 00 8b 02 01 37 b0 00 07")];
        let reading = read_one(0x37b0, 0x0001, "LAMZU Aurora 8K Receiver", &paro);
        assert_eq!((reading.id.as_str(), reading.name.as_str(), reading.level), ("37b0:000d", "LAMZU Paro", Some(52)));
        let silent = [asked(QUESTION), level, whose, Silence, Silence, Silence];
        let reading = read_one(0x36a7, 0xa882, "WLMOUSE 1K RECEIVER", &silent);
        assert_eq!((reading.id.as_str(), reading.name.as_str()), ("36a7:a882", "WLMOUSE wireless mouse"));
        // Somebody else was talking to the receiver, and it had said it before.
        let silent = [
            asked(QUESTION),
            there_is("00 a4 00 02 02 00 83"),
            asked(QUESTION),
            there_is("00 a4 00 02 02 00 83"),
            asked(WHOSE),
            Silence,
            Silence,
            Silence,
        ];
        assert_eq!(read_one(0x37b0, 0x0001, "LAMZU Aurora 8K Receiver", &silent).name, "LAMZU Paro");
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |vendor, product, all: &[Caps]| (DRIVER.supports)(&fake::device_with(vendor, product, all, &[]));
        assert!(supports(0x37b0, 0x0048, &[POINTER, CONTROL]));
        // The first WLmouse Beast X is other electronics, and a loader has no pointer.
        assert!(!supports(0x36a7, 0xa887, &[POINTER, Caps { page: 0xff1c, usage: 0x92, input: 64, output: 64, feature: 0 }]));
        assert!(!supports(0x3770, 0x1136, &[CONTROL]));
        // Keyboards of another factory have almost the same collection.
        assert!(!supports(0x3151, 0x5031, &[POINTER, Caps { usage: 0x0002, ..CONTROL }]));
    }
}
