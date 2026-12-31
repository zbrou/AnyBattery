//! ATK and VXE mice that are not CompX inside: the ones of the NearLink radio ("NK": R1 NK, A9
//! Plus 2.0, A9 Pro Max 3.0, ZERO...) and the ones of the Holtek 8K Nano receiver.
//!
//! The first ones have a collection of 64 bytes, always in report 8:
//!
//! ```text
//! question  08 KK 72 02 00 TT CC 01    KK sum of what follows   TT 1 by the receiver, 0 by the cable
//! answer    08 72 00 .. .. CC LL VV    LL length   VV value     CC 07 level, 0F charging
//! ```
//!
//! The Holtek ones are asked for their settings in a feature report, `00 82`, and the answer is an
//! input report that carries the level, if it is charging and if the mouse is there.
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`atk_bitmouse.cpp`), [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol)
//! (`docs/vxe-r1-nk-testing.md`, `captures/vxe-r1-nk`) and
//! [HaloBattery](https://github.com/HeyOkay/HaloBattery) (issues 350 and 671).

use super::mice;
use super::{Driver, id};
use crate::hid::{self, Access, Caps, Collection, HidDevice, Port};
use crate::model::{Kind, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver {
    name: "atk",
    supports: |d| {
        d.vendor == VENDOR
            && mice::is_mouse(d)
            && match d.product {
                0x108b | 0x108c => d.has(x1_control(d.product)),
                _ => d.has(near_link) || d.has(holtek),
            }
    },
    read,
};

const VENDOR: u16 = 0x373b;
/// What ATK HUB knows as receivers. The rest are mice on their cable.
#[rustfmt::skip]
const RECEIVERS: &[u16] = &[
    0x1216, 0x11dc, 0x1155, 0x124f, 0x1290, 0x1291, 0x12af, 0x12cd, 0x12d1, 0x12ea, 0x12f5, 0x1302, 0x1315, 0x1332, 0x133e,
    0x133f, 0x1346, 0x1347, 0x1348, 0x134b, 0x1375, 0x1178, 0x10f0,
];
const LEVEL: u8 = 0x07;
const CHARGING: u8 = 0x0f;

fn near_link(c: &Collection) -> bool {
    c.caps == Caps { page: 0xff05, usage: 0x0001, input: 64, output: 64, feature: 0 }
}

fn holtek(c: &Collection) -> bool {
    c.caps == Caps { page: 0xff10, usage: 0x0001, input: 65, output: 65, feature: 9 }
}

// https://github.com/HeyOkay/HaloBattery/pull/279 (captures on both transports)
// https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/3090
const X1: &[mice::Mouse] = &[mice::mouse(0x373b_108c, 0x373b_108b, "ATK X1 Ultimate")];

fn x1_control(product: u16) -> impl Fn(&Collection) -> bool {
    let page = if product == 0x108c { 0xffb3 } else { 0xffb2 };
    move |c| c.interface == Some(1) && c.caps == Caps { page, usage: 1, input: 64, output: 64, feature: 0 }
}

fn read_x1(device: &HidDevice, reading: Reading) -> Reading {
    let Some(mut port) = device.open(Access::Talk, x1_control(device.product)) else { return reading };
    // A single power request per handle, starting at sequence number one.
    let report = if reading.wired { 4 } else { 5 };
    let request = [report, 1, 0, 0x1a];
    let status = hid::ask_within(&mut *port, &request, Duration::from_millis(650), |r| match r {
        [_, _, _, _, _, _, _, _, level @ 0..=100, charging @ 0..=1, ..] if r.starts_with(&request) => {
            Some((*level, *charging == 1))
        }
        _ => None,
    });
    match status {
        Some((level, charging)) => reading.level(level).power(mice::power(charging, level)),
        None => reading,
    }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    if let Some(reading) = mice::known(X1, device) {
        return vec![read_x1(device, reading)];
    }
    let label = device.label.trim();
    let lower = label.to_lowercase();
    let wired = !RECEIVERS.contains(&device.product) && !["dongle", "receiver"].iter().any(|word| lower.contains(word));
    let name = match (wired, lower.contains("atk") || lower.contains("vxe")) {
        (true, true) => label.to_string(),
        (_, true) => mice::called(device, ""),
        _ => mice::called(device, "ATK"),
    };
    // A receiver does not say which mouse it has, so each cable is a mouse of its own.
    let reading = Reading::new(id(device), name, Kind::Mouse).wired(wired);
    let found = if device.has(near_link) {
        device.open(Access::Talk, near_link).and_then(|mut port| read_near_link(&mut *port, wired))
    } else {
        device.open(Access::Talk, holtek).and_then(|mut port| read_holtek(&mut *port))
    };
    match found {
        Some((level, charging)) => vec![reading.level(level).power(mice::power(charging, level))],
        None => vec![reading],
    }
}

/// Silence means that the mouse is asleep or off.
fn read_near_link(port: &mut dyn Port, wired: bool) -> Option<(u8, bool)> {
    let level = ask(port, wired, LEVEL).filter(|level| (1..=100).contains(level))?;
    Some((level, wired || ask(port, wired, CHARGING) == Some(1)))
}

fn ask(port: &mut dyn Port, wired: bool, command: u8) -> Option<u8> {
    let mut request = [0x08, 0, 0x72, 0x02, 0x00, !wired as u8, command, 0x01];
    request[1] = request[2..].iter().fold(0, |sum: u8, byte| sum.wrapping_add(*byte));
    hid::ask(port, &request, Duration::from_millis(700), |r| match r {
        [0x08, 0x72, 0x00, _, _, c, 1..=57, value, ..] if *c == command => Some(*value),
        _ => None,
    })
}

fn read_holtek(port: &mut dyn Port) -> Option<(u8, bool)> {
    port.flush();
    if !port.set_feature(&[0x00, 0x82]) {
        return None;
    }
    let settings = hid::wait_for(port, Duration::from_millis(700), &mut |r| match r {
        [0x00, 0x82, _, _, _, _, _, _, _, battery, there, ..] => Some((*battery, *there)),
        _ => None,
    });
    let (battery, there) = settings?;
    let level = battery & 0x7f;
    (there != 0 && (1..=100).contains(&level)).then_some((level, battery & 0x80 != 0))
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};
    use crate::model::Power;

    const NEAR_LINK: Caps = Caps { page: 0xff05, usage: 0x0001, input: 64, output: 64, feature: 0 };
    const HOLTEK: Caps = Caps { page: 0xff10, usage: 0x0001, input: 65, output: 65, feature: 9 };
    const POINTER: Caps = Caps { page: 0x0001, usage: 0x0002, input: 8, output: 0, feature: 0 };

    fn read_one(product: u16, label: &str, caps: Caps, steps: &[fake::Step]) -> Reading {
        let device = HidDevice { label: label.into(), ..fake::device_with(VENDOR, product, &[POINTER, caps], steps) };
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    #[test]
    fn x1_nearlink_only_uses_the_matching_power_report() {
        for (product, page, steps, expected) in [
            (
                0x108c,
                0xffb3,
                vec![
                    Write(hex("05 01 00 1a")),
                    Input(hex("05 01 00 00 00 00 00 00 00 00")),
                    Input(hex("05 02 00 1a 00 00 00 00 50 00")),
                    Input(hex("05 01 00 1a 00 00 00 00 65 00")),
                    Input(hex("05 01 00 1a 00 00 00 00 5b 00")),
                ],
                (Some(91), Power::OnBattery, false),
            ),
            (
                0x108b,
                0xffb2,
                vec![
                    Write(hex("04 01 00 1a")),
                    Input(hex("05 01 00 1a 00 00 00 00 40 00")),
                    Input(hex("04 01 00 1a 00 00 00 00 61 01")),
                ],
                (Some(97), Power::Charging, true),
            ),
        ] {
            let mut d = fake::device_with(VENDOR, product, &[POINTER, Caps { page, ..NEAR_LINK }], &steps);
            d.collections[1].interface = Some(1);
            assert!((DRIVER.supports)(&d));
            let r = read(&d).remove(0);
            assert_eq!((r.level, r.power, r.wired), expected);
            d.collections[1].caps.page ^= 1;
            assert!(!(DRIVER.supports)(&d));
        }
    }

    /// A VXE R1 NK by its receiver and on its cable, as it was captured.
    #[test]
    fn reads_a_near_link_mouse() {
        let steps = [
            Write(hex("08 7d 72 02 00 01 07 01")),
            Input(hex("08 72 00 05 00 07 01 57 ed 0f")),
            Write(hex("08 85 72 02 00 01 0f 01")),
            Input(hex("08 72 00 05 00 0f 01 00 ed 0f")),
        ];
        let reading = read_one(0x1216, "NK mouse NANO dongle", NEAR_LINK, &steps);
        assert_eq!((reading.level, reading.power, reading.name.as_str()), (Some(87), Power::OnBattery, "ATK wireless mouse"));
        let steps = [Write(hex("08 7c 72 02 00 00 07 01")), Input(hex("08 72 00 3b 00 07 01 58 f9 0f"))];
        let reading = read_one(0x124c, "VXE R1 NK", NEAR_LINK, &steps);
        assert_eq!((reading.level, reading.power, reading.wired), (Some(88), Power::Charging, true));
        assert_eq!(reading.name, "VXE R1 NK");
    }

    #[test]
    fn answers_for_others_are_ignored() {
        let steps = [
            Write(hex("08 7d 72 02 00 01 07 01")),
            Input(hex("08 72 00 05 00 0f 01 01")), // whether it charges, for another program
            Input(hex("08 7d 72 02 00 01 07 01")), // our own question
            Input(hex("08 72 ff 05 00 07 01 30")), // an error
            Input(hex("08 72 00 05 00 07 01 2d")),
            Write(hex("08 85 72 02 00 01 0f 01")),
            Input(hex("08 72 00 05 00 0f 01 01")),
        ];
        let reading = read_one(0x11dc, "", NEAR_LINK, &steps);
        assert_eq!((reading.level, reading.power), (Some(45), Power::Charging));
        assert_eq!(read_one(0x133f, "", NEAR_LINK, &[Write(hex("08 7d")), Silence]).level, None);
        let zero = [Write(hex("08 7d")), Input(hex("08 72 00 05 00 07 01 00"))];
        assert_eq!(read_one(0x133f, "", NEAR_LINK, &zero).level, None);
    }

    #[test]
    fn reads_the_holtek_receiver() {
        let ask = SetFeature(hex("00 82"));
        for (answer, level, power) in [
            ("00 82 01 02 00 00 00 00 00 4b 01", Some(75), Power::OnBattery),
            ("00 82 01 02 00 00 00 00 00 cb 01", Some(75), Power::Charging),
            ("00 82 01 02 00 00 00 00 00 4b 00", None, Power::OnBattery),
            ("00 82 01 02 00 00 00 00 00 00 01", None, Power::OnBattery),
        ] {
            let news = Input(hex("00 12 01 02 00 00 00 00 00 11 01"));
            let reading = read_one(0x1178, "NK mouse 8K NANO dongle", HOLTEK, &[ask.clone(), news, Input(hex(answer))]);
            assert_eq!((reading.level, reading.power), (level, power), "{answer}");
        }
        assert_eq!(read_one(0x10f0, "", HOLTEK, &[ask, Silence]).level, None);
    }

    #[test]
    fn only_these_mice_are_asked() {
        let supports = |vendor, all: &[Caps]| (DRIVER.supports)(&fake::device_with(vendor, 0x1216, all, &[]));
        // The CompX mice of the brand have a shorter collection in the same page.
        assert!(!supports(VENDOR, &[POINTER, Caps { usage: 0, input: 8, output: 0, ..NEAR_LINK }]));
        assert!(!supports(VENDOR, &[NEAR_LINK]) && !supports(0x3554, &[POINTER, NEAR_LINK]));
    }
}
