//! Mice with Evision electronics: Redragon K1NG M999, HECATE G3M Pro and the first WLmouse Beast X
//! 4K. The Lenovo Legion M410 answers the same and is not here because another module has it.
//!
//! One question in report 4, the same that the keyboards of this factory answer:
//!
//! ```text
//! question  04 II II 1A VV                       II any number, VV depends on the brand
//! answer    04 II II 1A .. 00 00 AA PP ST        AA FE or FF when it is asleep   PP percentage
//!                                                ST 0 on battery, 1 or 2 charging
//! ```
//!
//! Only the mice of the table are asked. Some receivers of keyboards with this same collection
//! type whatever they do not understand, as if somebody pressed those keys.
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`redragon_evision.cpp`, from a capture of the program of Redragon), its
//! [version in Rust](https://github.com/ferloom/Wireless-Device-Battery-Monitor) (`evision.rs`,
//! `wlmouse.rs`, issues 508 and 1272).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Caps, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "evision_mouse", supports: |d| mice::known(MICE, d).is_some() && d.has(control), read };

const MICE: &[Mouse] = &[
    mouse(REDRAGON, 0, "Redragon K1NG M999"),
    mouse(HECATE, HECATE_CABLE, "HECATE G3M Pro"),
    mouse(0x36a7_a887, 0x36a7_a888, "WLmouse Beast X 4K"),
];

const REDRAGON: u32 = 0x320f_226f;
const HECATE: u32 = 0x320f_706e;
const HECATE_CABLE: u32 = 0x320f_706b;

fn control(c: &Collection) -> bool {
    c.caps == Caps { page: 0xff1c, usage: 0x0092, input: 64, output: 64, feature: 0 }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(reading) = mice::known(MICE, device) else { return Vec::new() };
    let number = mice::number(device);
    // The number goes back in the answer. Theirs is the sum of the rest, and zero in WLmouse.
    let (id, variant) = match number {
        REDRAGON => (0x1c, 0x02),
        HECATE | HECATE_CABLE => (0x20, 0x06),
        _ => (0, 0),
    };
    mice::ask(device, reading, Access::Talk, control, |port| battery(port, id, variant, number == HECATE))
}

fn battery(port: &mut dyn Port, id: u8, variant: u8, one_is_full: bool) -> Option<(u8, Power)> {
    hid::ask(port, &[0x04, id, 0, 0x1a, variant], Duration::from_millis(1_000), |r| match r {
        [0x04, a, b, 0x1a, _, 0, 0, awake, level @ 1..=100, state @ 0..=2, ..]
            if (id == 0 || (*a, *b) == (id, 0)) && *awake < 0xfe =>
        {
            let charging = *state == 2 || *state == 1 && !one_is_full;
            Some((*level, mice::power(charging, *level)))
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};

    const CONTROL: Caps = Caps { page: 0xff1c, usage: 0x0092, input: 64, output: 64, feature: 0 };

    fn read_one(vendor: u16, product: u16, steps: &[fake::Step]) -> Reading {
        let device = fake::device(vendor, product, CONTROL, steps);
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// What owners saw in each mouse, next to the program of its brand.
    #[test]
    fn reads_real_mice() {
        for (vendor, product, question, answer, level, power) in [
            (0x320f, 0x226f, "04 1c 00 1a 02", "04 1c 00 1a 02 00 00 00 61 00", 97, Power::OnBattery),
            (0x36a7, 0xa887, "04 00 00 1a 00", "04 c0 13 1a 00 00 00 00 60 00", 96, Power::OnBattery),
            (0x36a7, 0xa888, "04 00 00 1a 00", "04 00 00 1a 00 00 00 00 60 01", 96, Power::Charging),
            (0x320f, 0x706e, "04 20 00 1a 06", "04 20 00 1a 06 00 00 00 40 01", 64, Power::OnBattery),
            (0x320f, 0x706e, "04 20 00 1a 06", "04 20 00 1a 06 00 00 00 40 02", 64, Power::Charging),
        ] {
            let reading = read_one(vendor, product, &[Write(hex(question)), Input(hex(answer))]);
            assert_eq!((reading.level, reading.power), (Some(level), power), "{vendor:04x}:{product:04x}");
        }
    }

    #[test]
    fn wrong_answers_are_ignored() {
        let steps = [
            Write(hex("04 1c 00 1a 02")),
            Input(hex("04 1c 00 1a 02 00 00 00 00 00")), // our own question
            Input(hex("04 07 00 1a 02 00 00 00 61 00")), // the program of Redragon is asking too
            Input(hex("04 1c 00 1b 02 00 00 00 61 00")),
            Input(hex("04 1c 00 1a 02 00 00 ff 61 00")), // asleep
            Silence,
        ];
        assert_eq!(read_one(0x320f, 0x226f, &steps).level, None);
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        // Keyboards with the same collection.
        for product in [0x5088, 0x5055, 0x5048, 0x511c] {
            assert!(!(DRIVER.supports)(&fake::device(0x320f, product, CONTROL, &[])));
        }
    }
}
