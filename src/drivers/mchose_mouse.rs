//! MCHOSE mice: L7, M7, A7, K7, A5 V2 and their variants. The first A5 is in
//! [`super::drivercore`].
//!
//! There are two generations, that share the page of their collection but not the way of asking:
//!
//! - The older ones have feature reports 0x12 and 0x11, where every byte is inverted, also the
//!   empty ones. Command 6 gives vendor, model, version, link, percentage and whether it charges.
//!   A mouse that is asleep leaves everything empty. The question is lost when it is read, so it
//!   is sent again every time.
//! - The newer ones have report 0x4D, with a checksum. Command 0x0900 gives the link, whether it
//!   charges and the percentage. A question like this one keeps the mouse awake.
//!
//! Sources: [mchose-linux](https://github.com/alexfrih/mchose-linux) (`PROTOCOL.md`),
//! [MchoseBatteryTray](https://github.com/HifumiDaisuki01/MchoseBatteryTray) (`PROTOCOL.md`),
//! [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) (`mchose.cpp`,
//! `mchose_modern.cpp`) and [HaloBattery](https://github.com/HeyOkay/HaloBattery)
//! (`docs/protocols.md`), which published what an M7 Ultra answers.

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver {
    name: "mchose_mouse",
    supports: |d| {
        (d.vendor == MCHOSE && d.bus == Bus::Usb && d.has(older))
            || mice::known(MICE, d).is_some() && (d.has(older) || d.has(newer))
    },
    read,
};

const MCHOSE: u16 = 0x5253;

/// The vendor 3837 is the one of the electronics, so it is shared with keyboards and headsets.
#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x5253_1020, 0x5253_0031, "MCHOSE wireless mouse"), // L7, M7, A7 and K7
    mouse(0,           0x3837_4016, "MCHOSE L7 Ultra+"),
    mouse(0x3837_100c, 0x41e4_1101, "MCHOSE A5 V2 Ultra"),
    mouse(0x41e4_1102, 0x41e4_1101, "MCHOSE A5 V2 Ultra"),
    mouse(0x3837_100b, 0x3837_4021, "MCHOSE A7 V2 Ultra+"),
    mouse(0x3837_1001, 0,           "MCHOSE K7 Ultra"),
    mouse(0x3837_1014, 0x3837_4028, "MCHOSE K7 V2 Ultra+"),
    mouse(0x3837_1018, 0,           "MCHOSE A7 V3 Ultra+"),
    mouse(0x3837_101c, 0,           "MCHOSE V7 Pro"),
];

fn older(c: &Collection) -> bool {
    (c.caps.page, c.caps.usage, c.caps.feature) == (0xff01, 0x0001, 65)
}

fn newer(c: &Collection) -> bool {
    (c.caps.page, c.caps.usage, c.caps.input, c.caps.output) == (0xff01, 0x0001, 64, 64)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let reading = mice::known(MICE, device).unwrap_or_else(|| mice::unknown(device, "MCHOSE"));
    if device.has(older) {
        mice::ask(device, reading, Access::Features, older, ask_older)
    } else {
        mice::ask(device, reading, Access::Talk, newer, |port| ask_newer(port).or_else(|| ask_newer(port)))
    }
}

/// Some receivers answer in one report and some in the other, which is shorter.
fn ask_older(port: &mut dyn Port) -> Option<(u8, Power)> {
    [(0x12, 65), (0x12, 65), (0x11, 21), (0x11, 21)].into_iter().find_map(|(report, length)| {
        let mut request = vec![0xff; port.caps().feature as usize];
        request[..2].copy_from_slice(&[report, !6]);
        if !port.set_feature(&request) {
            return None;
        }
        port.pause(Duration::from_millis(120));
        let answer = port.get_short_feature(report, length)?;
        let data: Vec<u8> = answer.get(2..13)?.iter().map(|byte| !byte).collect();
        let vendor = u16::from_le_bytes([data[0], data[1]]);
        let ours = answer[..2] == [report, !6] && matches!(vendor, MCHOSE | 0x3837 | 0x41e4);
        let (level, charging) = (data[9], data[10] != 0);
        (ours && (1..=100).contains(&level)).then(|| (level, mice::power(charging, level)))
    })
}

fn ask_newer(port: &mut dyn Port) -> Option<(u8, Power)> {
    let request = [0x4d, 1, 1, 0, 0, 9, 0, 0, 8];
    hid::ask(port, &request, Duration::from_millis(400), |r| {
        let length = match r {
            [0x4d, 1, _, length @ 14..=54, 0, 9, ..] => *length as usize,
            _ => return None,
        };
        let sum = r.get(2..8 + length)?.iter().fold(0, |sum, byte| sum ^ byte);
        match r.get(8..)? {
            [0x37, 0x38, _, _, _, _, _, _, _, _, link, charging, level @ 0..=100, ..]
                if *link != 0 && r.get(8 + length) == Some(&sum) =>
            {
                Some((*level, mice::power(*charging == 1, *level)))
            }
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{Caps, fake, fake::Step::*};

    const OLDER: Caps = Caps { page: 0xff01, usage: 0x0001, input: 0, output: 0, feature: 65 };
    const NEWER: Caps = Caps { page: 0xff01, usage: 0x0001, input: 64, output: 64, feature: 0 };

    fn read_one(vendor: u16, product: u16, label: &str, caps: Caps, steps: &[fake::Step]) -> Reading {
        let device = HidDevice { label: label.into(), ..fake::device(vendor, product, caps, steps) };
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// An older report: number, command and data, with everything but the number inverted.
    fn inverted(report: u8, data: &str) -> Vec<u8> {
        let mut all = vec![0xff; 65];
        all[0] = report;
        all[1] = !6;
        hex(data).iter().enumerate().for_each(|(i, byte)| all[2 + i] = !byte);
        all
    }

    fn newer_answer(data: &str) -> Vec<u8> {
        let data = hex(data);
        let mut frame = vec![0x4d, 1, 1, data.len() as u8, 0, 9, 0, 0];
        frame.extend(&data);
        frame.push(frame[2..].iter().fold(0, |sum, byte| sum ^ byte));
        frame
    }

    /// What an M7 Ultra answered with 100 %.
    #[test]
    fn older_mice_answer_everything_inverted() {
        let ask = |report| SetFeature(inverted(report, ""));
        let steps = [
            ask(0x12),
            Feature(inverted(0x12, "")),
            ask(0x12),
            Silence,
            ask(0x11),
            Feature(inverted(0x11, "53 52 31 00 02 05 07 00 09 64 00 64")),
        ];
        let reading = read_one(0x5253, 0x1020, "MCHOSE M7 Ultra", OLDER, &steps);
        assert_eq!((reading.level, reading.power, reading.name.as_str()), (Some(100), Power::OnBattery, "MCHOSE M7 Ultra"));
        // An A5 V2 Ultra charging on its cable.
        let steps = [ask(0x12), Feature(inverted(0x12, "e4 41 01 11 01 02 03 04 00 48 01"))];
        let reading = read_one(0x41e4, 0x1101, "", OLDER, &steps);
        assert_eq!((reading.level, reading.power, reading.id.as_str()), (Some(72), Power::Charging, "3837:100c"));
        // Asleep, and the answer of something that is not a mouse of theirs.
        let steps = [
            ask(0x12),
            Feature(inverted(0x12, "")),
            ask(0x12),
            Feature(inverted(0x12, "da 0b 31 00 02 05 07 00 09 64 00")),
            ask(0x11),
            Feature(inverted(0x11, "53 52 31 00 02 05 07 00 09 ff 00")),
            ask(0x11),
            Silence,
        ];
        assert_eq!(read_one(0x5253, 0x1020, "", OLDER, &steps).level, None);
    }

    /// The K7 V2 Ultra+ of BatteryHub: 29 % by the receiver and 25 % charging on the cable.
    #[test]
    fn newer_mice_have_a_checksum() {
        let ask = Write(hex("4d 01 01 00 00 09 00 00 08"));
        let steps = [ask.clone(), Input(newer_answer("37 38 23 20 00 00 00 00 00 00 02 00 1d 00"))];
        let reading = read_one(0x3837, 0x1014, "", NEWER, &steps);
        assert_eq!((reading.level, reading.power), (Some(29), Power::OnBattery));
        let steps = [ask.clone(), Input(newer_answer("37 38 23 20 00 00 00 00 00 00 01 01 19 00"))];
        let reading = read_one(0x3837, 0x4028, "", NEWER, &steps);
        assert_eq!((reading.level, reading.power, reading.id.as_str()), (Some(25), Power::Charging, "3837:1014"));
        // It is off, it does not add up, and our own question.
        let mut wrong = newer_answer("37 38 23 20 00 00 00 00 00 00 02 00 1d 00");
        wrong[20] = 0x30;
        let steps = [
            ask.clone(),
            Input(newer_answer("ff")),
            Input(wrong),
            Input(hex("4d 01 01 00 00 09 00 00 08")),
            Silence,
            ask,
            Input(newer_answer("37 38 23 20 00 00 00 00 00 00 00 00 1d 00")),
        ];
        assert_eq!(read_one(0x3837, 0x1018, "", NEWER, &steps).level, None);
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |vendor, product, caps| (DRIVER.supports)(&fake::device(vendor, product, caps, &[]));
        assert!(supports(0x5253, 0x9999, OLDER));
        // Keyboards and headsets with the same vendor.
        assert!(!supports(0x3837, 0x1015, Caps { page: 0xff80, ..NEWER }) && !supports(0x3837, 0x6011, NEWER));
        assert!(!supports(0x41e4, 0x2001, OLDER) && !supports(0x5253, 0x1020, Caps { page: 0xff0b, ..OLDER }));
    }
}
