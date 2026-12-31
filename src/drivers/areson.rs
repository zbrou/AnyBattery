//! Mice with Areson electronics: Redragon M913, M915, M693, M719 and M994, the first Pulsar X2 and
//! LAMZU Atlantis, Endgame Gear XM2we, DAREU EM901X, i-Rocks M31R and others.
//!
//! They use the frames of [`super::compx`], by another way: the question is a feature report of
//! one collection, and the answer arrives as an input report, with number 9, in another one.
//!
//! Some give the level in percent and others count tens, from 0 to 10. More than 10 can only be
//! a percentage. A receiver nobody has compared with the program of its brand is only believed
//! then.
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`docs/areson.md`, `areson.cpp`, `endgame_we.cpp`),
//! [m913-ctl](https://github.com/Qehbr/m913-ctl),
//! [redragon-mouse-linux](https://github.com/rajchauhan28/redragon-mouse-linux) (`PROTOCOL.md`)
//! and [HaloBattery](https://github.com/HeyOkay/HaloBattery) (`docs/protocols.md`, issue 309).

use super::Driver;
use super::compx::{answer, request};
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Bus, Caps, Collection, HidDevice, Port};
use crate::model::{Reading, Trust};
use std::time::Duration;

pub const DRIVER: Driver = Driver {
    name: "areson",
    supports: |d| {
        (mice::known(MICE, d).is_some() || d.vendor == ARESON && d.bus == Bus::Usb) && d.has(questions) && d.has(answers)
    },
    read,
};

const ARESON: u16 = 0x25a7;
const ENDGAME_GEAR: u16 = 0x3367;
const LINK: u8 = 0x03;
const POWER: u8 = 0x04;
const WAIT: Duration = Duration::from_millis(500);

#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x25a7_fa07, 0x25a7_fa08, "Redragon wireless mouse"), // M913, M915RGB-WL, M991, M808-KS
    mouse(0x25a7_fa7e, 0x25a7_fab0, "Redragon M719 Invader Pro"),
    mouse(0x25a7_fa09, 0,           "Redragon M801P Sniper Pro"),
    mouse(0x25a7_fa7c, 0x25a7_fa7b, ""), // Redragon M693 and M994, Pulsar X2, LAMZU Atlantis, Fantech, AJAZZ, VGN
    mouse(0x25a7_fa4a, 0,           ""), // ARDOR GAMING Renegade
    mouse(0x25a7_fa3f, 0,           ""), // VSG Aquila Fly
    mouse(0x25a7_fa0f, 0x25a7_fa0c, "AQIRYS Polaris Wireless"),
    mouse(0x25a7_fa99, 0,           "Xtrfy M4 RGB Wireless"),
    mouse(0x3367_1961, 0x3367_1962, "Endgame Gear XM2we / OP1we"),
    mouse(0x3367_1960, 0,           "Endgame Gear XM2we / OP1we"),
    mouse(0x260d_1074, 0x260d_1090, "DAREU EM901X / A950"),
    mouse(0x260d_1125, 0,           "Sharkoon SKILLER SGM50W"),
    mouse(0x14a5_c009, 0x14a5_c010, "i-Rocks M31R"),
];

/// Seen to count tens, by their owners or by the people who wrote a program for them.
const TENS: &[u16] = &[0xfa07, 0xfa08, 0xfa7e, 0xfab0, 0xfa4a, 0xfa3f, 0xfa0f, 0xfa0c];
/// Never compared with anything.
const UNPROVEN: &[u16] = &[0xfa09, 0xfa99];

fn questions(c: &Collection) -> bool {
    c.caps == Caps { page: 0xff02, usage: 0x0002, input: 0, output: 0, feature: 17 }
}

fn answers(c: &Collection) -> bool {
    c.caps.page == 0xff01 && c.caps.usage < 2 && (c.caps.input, c.caps.output, c.caps.feature) == (17, 0, 0)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let known = mice::known(MICE, device);
    let proven = known.is_some() && !(device.vendor == ARESON && UNPROVEN.contains(&device.product));
    let reading = known.unwrap_or_else(|| mice::unknown(device, ""));
    let ports = (device.open(Access::Features, questions), device.open(Access::Talk, answers));
    let (Some(mut questions), Some(mut answers)) = ports else { return vec![reading] };
    let mut ask = |command| ask(&mut *questions, &mut *answers, command);

    // The receiver repeats the last level of a mouse that is off. The one of Endgame Gear also
    // loses its mouse while it charges, but then it says so.
    let link = if reading.wired { None } else { ask(LINK).map(|data| data[0] != 0) };
    if link == Some(false) && device.vendor != ENDGAME_GEAR {
        return vec![reading];
    }
    let Some([raw, charging, ..]) = ask(POWER).or_else(|| if link.is_some() { ask(POWER) } else { None }) else {
        return vec![reading];
    };
    let charging = charging != 0;
    if !charging && (link == Some(false) || raw == 0 && link.is_none()) {
        return vec![reading];
    }
    let tens = device.vendor == ARESON && TENS.contains(&device.product);
    let (level, trust) = match raw {
        11..=100 => (raw, Trust::Exact),
        0..=10 if tens => (raw * 10, Trust::Steps),
        0..=10 if proven => (raw, Trust::Exact),
        _ => return vec![reading],
    };
    vec![reading.level(level).trust(trust).power(mice::power(charging, level))]
}

fn ask(questions: &mut dyn Port, answers: &mut dyn Port, command: u8) -> Option<[u8; 10]> {
    answers.flush();
    if !questions.set_feature(&request(command)) {
        return None;
    }
    hid::wait_for(answers, WAIT, &mut |r| answer(r, command))
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};
    use crate::model::Power;

    const QUESTIONS: Caps = Caps { page: 0xff02, usage: 0x0002, input: 0, output: 0, feature: 17 };
    const ANSWERS: Caps = Caps { page: 0xff01, usage: 0x0000, input: 17, output: 0, feature: 0 };

    fn ask_link() -> fake::Step {
        SetFeature(hex("08 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 4a"))
    }

    fn ask_power() -> fake::Step {
        SetFeature(hex("08 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 49"))
    }

    fn link(there: bool) -> fake::Step {
        Input(hex(if there {
            "09 03 00 00 00 01 01 00 00 00 00 00 00 00 00 00 47"
        } else {
            "09 03 00 00 00 01 00 00 00 00 00 00 00 00 00 00 48"
        }))
    }

    fn device(vendor: u16, product: u16, steps: &[fake::Step]) -> HidDevice {
        fake::device_with(vendor, product, &[QUESTIONS, ANSWERS], steps)
    }

    fn read_one(vendor: u16, product: u16, steps: &[fake::Step]) -> Reading {
        let device = device(vendor, product, steps);
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// Redragon M915RGB-WL when the program of Redragon showed 80 %, ARDOR Renegade at 70 %.
    #[test]
    fn some_count_tens() {
        for (product, frame, level) in [
            (0xfa07, "09 04 00 00 00 02 08 00 00 00 00 00 00 00 00 00 3e", 80),
            (0xfa4a, "09 04 00 00 00 02 07 00 00 00 00 00 00 00 00 00 3f", 70),
            (0xfa07, "09 04 00 00 00 02 00 00 00 00 00 00 00 00 00 00 46", 0),
        ] {
            let reading = read_one(0x25a7, product, &[ask_link(), link(true), ask_power(), Input(hex(frame))]);
            assert_eq!((reading.level, reading.trust, reading.power), (Some(level), Trust::Steps, Power::OnBattery));
        }
        let full = [ask_power(), Input(hex("09 04 00 00 00 02 0a 01 00 00 00 00 00 00 00 00 3b"))];
        let reading = read_one(0x25a7, 0xfa08, &full);
        assert_eq!(
            (reading.level, reading.power, reading.wired, reading.id.as_str()),
            (Some(100), Power::Full, true, "25a7:fa07")
        );
    }

    /// Real frames of a DAREU EM901X and of an i-Rocks M31R, compared with their programs.
    #[test]
    fn others_give_a_percentage() {
        let dareu = [ask_link(), link(true), ask_power(), Input(hex("09 04 00 00 00 02 5a 00 00 00 00 00 00 00 00 00 ec"))];
        let reading = read_one(0x260d, 0x1074, &dareu);
        assert_eq!((reading.level, reading.trust), (Some(90), Trust::Exact));
        let irocks = [ask_link(), link(true), ask_power(), Input(hex("09 04 00 00 00 02 4b 01 00 00 00 00 00 00 00 00 fa"))];
        let reading = read_one(0x14a5, 0xc009, &irocks);
        assert_eq!((reading.level, reading.power), (Some(75), Power::Charging));
        // Nearly empty, on a receiver that is known to count from 0 to 100.
        let empty = [ask_link(), link(true), ask_power(), Input(hex("09 04 00 00 00 02 08 00 00 00 00 00 00 00 00 00 3e"))];
        assert_eq!(read_one(0x25a7, 0xfa7c, &empty).level, Some(8));
    }

    #[test]
    fn a_small_number_from_an_unproven_receiver_says_nothing() {
        for product in [0xfa09, 0xfa48] {
            let steps = [ask_link(), link(true), ask_power(), Input(hex("09 04 00 00 00 02 08 00 00 00 00 00 00 00 00 00 3e"))];
            assert_eq!(read_one(0x25a7, product, &steps).level, None);
            let steps = [ask_link(), link(true), ask_power(), Input(hex("09 04 00 00 00 02 37 00 00 00 00 00 00 00 00 00 0f"))];
            assert_eq!(read_one(0x25a7, product, &steps).level, Some(55));
        }
    }

    #[test]
    fn a_receiver_without_its_mouse_repeats_an_old_level() {
        assert_eq!(read_one(0x25a7, 0xfa7c, &[ask_link(), link(false)]).level, None);
        // An XM2we that charges is not linked either.
        let level = |frame| Input(hex(frame));
        let old = [ask_link(), link(false), ask_power(), level("09 04 00 00 00 02 5a 00 00 00 00 00 00 00 00 00 ec")];
        assert_eq!(read_one(0x3367, 0x1961, &old).level, None);
        let charging = [ask_link(), link(false), ask_power(), level("09 04 00 00 00 02 5a 01 00 00 00 00 00 00 00 00 eb")];
        let reading = read_one(0x3367, 0x1961, &charging);
        assert_eq!((reading.level, reading.power), (Some(90), Power::Charging));
    }

    #[test]
    fn silence_and_other_reports_give_no_level() {
        assert_eq!(read_one(0x25a7, 0xfa07, &[ask_link(), Silence, ask_power(), Silence]).level, None);
        let steps = [
            ask_link(),
            link(true),
            ask_power(),
            Input(hex("09 0a 00 00 00 02 01 00 00 00 00 00 00 00 00 00 3f")), // a button was pressed
            Input(hex("09 04 00 00 00 02 08 00 00 00 00 00 00 00 00 00 3f")), // it does not add up
            Silence,
            ask_power(),
            Silence,
        ];
        assert_eq!(read_one(0x25a7, 0xfa07, &steps).level, None);
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        // Other receivers of the same factory, with shorter reports, speak another way.
        let short = [Caps { feature: 8, ..QUESTIONS }, Caps { input: 8, ..ANSWERS }];
        assert!(!(DRIVER.supports)(&fake::device_with(0x25a7, 0xfa61, &short, &[])));
        assert!(!(DRIVER.supports)(&fake::device_with(0x25a7, 0xfa07, &[QUESTIONS], &[])));
        assert!(!(DRIVER.supports)(&device(0x260d, 0x9999, &[])));
        assert!(!read(&device(0x25a7, 0xfa55, &[ask_link(), Silence, ask_power(), Silence]))[0].certain);
    }
}
