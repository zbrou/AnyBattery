//! Three VGN receiver families with numbered reports. The YJX models use yjx.rs.
//! https://github.com/wushuai0802/myfinder-device-battery/blob/26d75aade54f642c76a6052330733fe5824d5165/engine/providers/vgn_kc2.py#L1-L28
//! https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf77a3dcf62255b8d557134c2c61e344070/src/drivers/vgn_hub.rs#L30-L85
//! https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/vgn_protocol.cpp#L213-L255

use super::{Driver, id, mice};
use crate::hid::{self, Access, Collection, HidDevice};
use crate::model::{Kind, Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "vgn", supports, read };

#[derive(Clone, Copy)]
enum Family {
    Turbo,
    Extreme,
    King,
}

fn receiver(device: &HidDevice) -> Option<(Family, &'static str)> {
    match mice::number(device) {
        0x391d_1a20 => Some((Family::Turbo, "VGN Dragonfly 3 Turbo")),
        0x391d_1a21 => Some((Family::Turbo, "VGN Dragonfly 3 Turbo+")),
        0x391d_1a22 => Some((Family::Turbo, "VGN Dragonfly F1 V5 Turbo")),
        0x391d_1a23 => Some((Family::Turbo, "VGN Dragonfly F1 V5 Turbo+")),
        0x391d_1a35 => Some((Family::Turbo, "VGN Dragonfly 3 MINI Turbo")),
        0x391d_1a36 => Some((Family::Turbo, "VGN Dragonfly 3 MINI Turbo+")),
        0x391d_1a3b => Some((Family::Turbo, "VGN Dragonfly F1 V5 Air Turbo")),
        0x391d_1a3c => Some((Family::Turbo, "VGN Dragonfly F1 V5 Air Turbo+")),
        0x391d_1a3e => Some((Family::Turbo, "VGN Dragonfly 3 RT+")),
        0x391d_1a18 => Some((Family::Extreme, "VGN Dragonfly F1 V2 Extreme")),
        0x391d_1a29 => Some((Family::Extreme, "VGN Falcon 3 Extreme+")),
        0x391d_1a2a => Some((Family::Extreme, "VGN Falcon 3 Extreme")),
        0x372e_10ad => Some((Family::King, "VGN Dragonfly King")),
        0x9981_7002 => Some((Family::King, "VGN Dragonfly King")),
        _ => None,
    }
}

impl Family {
    fn accepts(self, c: &Collection) -> bool {
        let p = c.caps;
        match self {
            Self::Turbo => (p.page, p.usage, p.input, p.output) == (0xffc1, 1, 64, 64),
            Self::Extreme => (p.page, p.usage) == (0xffa0, 2) && p.input >= 4 && p.output >= 33,
            Self::King => (p.page, p.usage) == (0xff10, 0x10) && p.input >= 18 && p.output >= 9,
        }
    }

    fn request(self) -> &'static [u8] {
        match self {
            Self::Turbo => &[0xb3, 6],
            Self::Extreme => &[0xa0, 2, 0x25],
            Self::King => &[0x20, 0x11, 0, 1, 1, 0, 1, 0, 8],
        }
    }

    fn status(self, bytes: &[u8]) -> Option<(u8, Power)> {
        let (level, cable) = match (self, bytes) {
            (Self::Turbo, [0xb4, 6, ..]) => (bytes.get(20)? & 0x7f, false),
            (Self::Extreme, [0xa0, 2, 0x25, pct, ..]) => (*pct, false),
            (Self::King, [0x20, ..]) if bytes.get(8) == Some(&8) => (*bytes.get(17)?, bytes[16] & 2 == 0),
            _ => return None,
        };
        (1..=100).contains(&level).then(|| (level, mice::power(cable, level)))
    }
}

fn supports(device: &HidDevice) -> bool {
    receiver(device).is_some_and(|(family, _)| mice::is_mouse(device) && device.has(|c| family.accepts(c)))
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some((family, name)) = receiver(device) else { return Vec::new() };
    let reading = Reading::new(id(device), name, Kind::Mouse).unsure();
    mice::ask(
        device,
        reading,
        Access::Talk,
        |c| family.accepts(c),
        |port| hid::ask(port, family.request(), Duration::from_millis(450), |r| family.status(r)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::Caps;
    use crate::hid::fake::{self, Step::*, hex};

    fn check(number: u32, data: Caps, query: &str, wrong: &str, answer: &str, expected: u8) {
        let pointer = Caps { page: 1, usage: 2, input: 8, ..Caps::default() };
        let steps = [Write(hex(query)), Input(hex(wrong)), Input(hex(answer))];
        let d = fake::device_with((number >> 16) as u16, number as u16, &[pointer, data], &steps);
        assert!(supports(&d));
        let r = read(&d).remove(0);
        assert_eq!((r.level, r.certain), (Some(expected), false));
        assert!(d.fake.as_ref().is_some_and(|s| s.left() == 0));
    }

    #[test]
    fn turbo_checks_report_and_command_and_masks_the_high_bit() {
        let data = Caps { page: 0xffc1, usage: 1, input: 64, output: 64, feature: 0 };
        for pid in [0x1a20, 0x1a21, 0x1a22, 0x1a23, 0x1a35, 0x1a36, 0x1a3b, 0x1a3c, 0x1a3e] {
            check(
                0x391d_0000 | pid,
                data,
                "b3 06",
                "b4 07 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 21",
                "b4 06 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 ba",
                58,
            );
        }
        assert_eq!(Family::Turbo.status(&[0xb4, 6]), None);
        let mut reply = [0; 64];
        reply[..2].copy_from_slice(&[0xb4, 6]);
        for invalid in [0, 0x80, 101, 255] {
            reply[20] = invalid;
            assert_eq!(Family::Turbo.status(&reply), None);
        }
    }

    #[test]
    fn extreme_checks_the_subcommand() {
        let data = Caps { page: 0xffa0, usage: 2, input: 33, output: 33, feature: 0 };
        for pid in [0x1a18, 0x1a29, 0x1a2a] {
            check(0x391d_0000 | pid, data, "a0 02 25", "a0 02 26 40", "a0 02 25 2d", 45);
        }
    }

    #[test]
    fn king_checks_the_status_field_before_accepting_a_level() {
        let data = Caps { page: 0xff10, usage: 0x10, input: 32, output: 32, feature: 0 };
        for number in [0x372e_10ad, 0x9981_7002] {
            check(
                number,
                data,
                "20 11 00 01 01 00 01 00 08",
                "20 00 00 00 00 00 00 00 09 00 00 00 00 00 00 00 00 30",
                "20 00 00 00 00 00 00 00 08 00 00 00 00 00 00 00 02 3b",
                59,
            );
        }
    }
}
