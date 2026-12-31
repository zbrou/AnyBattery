//! Rapoo mice of the VT and MT series (vendor 24AE).
//!
//! They are never asked. Their receiver tells the level on its own every few seconds while the
//! mouse is being used. There are two kinds of report:
//!
//! ```text
//! 07 L. .. .. .. .. .. ST PP .. .. .. .. NN NN   mice since the VT3
//! BB B0 .. .. .. ST PP                           older ones
//! ```
//!
//! ST is 1 on battery and 2 or 3 while it charges, and PP the percentage. The first kind also has
//! the number that the mouse has on its cable, so it says which mouse is behind the receiver.
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`docs/rapoo.md`, `rapoo_protocol.h`), its
//! [version in Rust](https://github.com/ferloom/Wireless-Device-Battery-Monitor) (`rapoo.rs`,
//! issues 424 and 1288) and [BatteryTray](https://github.com/qu1ncky/BatteryTray)
//! (`passive_mice.rs`).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{Collection, HidDevice};
use crate::model::Reading;
use std::time::Duration;

pub const DRIVER: Driver =
    Driver { name: "rapoo", supports: |d| d.vendor == VENDOR && d.has(news_channel) && mice::is_mouse(d), read };

const VENDOR: u16 = 0x24ae;

/// From the list of Rapoo Hub. Most of them just call themselves "Rapoo Gaming Device".
#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x24ae_1410, 0x24ae_4610, "Rapoo VT0"),
    mouse(0x24ae_14a1, 0x24ae_46a1, "Rapoo VT0 Air Max"),
    mouse(0x24ae_1420, 0x24ae_4620, "Rapoo VT0 Max"),
    mouse(0x24ae_144a, 0x24ae_464a, "Rapoo VT0 Max Master"),
    mouse(0x24ae_1415, 0x24ae_4615, "Rapoo VT1"),
    mouse(0x24ae_1444, 0x24ae_4644, "Rapoo VT1 Max"),
    mouse(0x24ae_1b0a, 0x24ae_4b0a, "Rapoo VT1S Max V2"),
    mouse(0x24ae_146a, 0x24ae_466a, "Rapoo VT1S V2"),
    mouse(0x24ae_1422, 0x24ae_4622, "Rapoo VT2"),
    mouse(0x24ae_1b12, 0x24ae_4b12, "Rapoo VT2 Air Max V2"),
    mouse(0x24ae_1423, 0x24ae_4623, "Rapoo VT2 Max"),
    mouse(0x24ae_1475, 0x24ae_4675, "Rapoo VT2 Max Master V2"),
    mouse(0x24ae_1b09, 0x24ae_4b09, "Rapoo VT2 Max V2"),
    mouse(0x24ae_1b20, 0x24ae_4b20, "Rapoo VT2 RT V2"),
    mouse(0x24ae_1468, 0x24ae_4668, "Rapoo VT2 V2"),
    mouse(0x24ae_14a4, 0x24ae_46a4, "Rapoo VT2K Max"),
    mouse(0x24ae_1b13, 0x24ae_4b13, "Rapoo VT2S Air Max V2"),
    mouse(0x24ae_1476, 0x24ae_4676, "Rapoo VT2S Max Master V2"),
    mouse(0x24ae_1b04, 0x24ae_4b04, "Rapoo VT2S Max V2"),
    mouse(0x24ae_145d, 0x24ae_465d, "Rapoo VT2S V2"),
    mouse(0x24ae_1412, 0x24ae_4612, "Rapoo VT3"),
    mouse(0x24ae_1b0c, 0x24ae_4b0c, "Rapoo VT3 Air Max V2"),
    mouse(0x24ae_1417, 0x24ae_4617, "Rapoo VT3 Max"),
    mouse(0x24ae_146d, 0x24ae_466d, "Rapoo VT3 Max Master V2"),
    mouse(0x24ae_1b06, 0x24ae_4b06, "Rapoo VT3 Max V2"),
    mouse(0x24ae_14a5, 0x24ae_46a5, "Rapoo VT3 Pro V2"),
    mouse(0x24ae_1462, 0x24ae_4662, "Rapoo VT3 V2"),
    mouse(0x24ae_1411, 0x24ae_4611, "Rapoo VT3S"),
    mouse(0x24ae_14a2, 0x24ae_46a2, "Rapoo VT3S Air Max"),
    mouse(0x24ae_1b0d, 0x24ae_4b0d, "Rapoo VT3S Air Max V2"),
    mouse(0x24ae_1421, 0x24ae_4621, "Rapoo VT3S Max"),
    mouse(0x24ae_146e, 0x24ae_466e, "Rapoo VT3S Max Master V2"),
    mouse(0x24ae_144b, 0x24ae_464b, "Rapoo VT3S Max V2"),
    mouse(0x24ae_1b07, 0x24ae_4b07, "Rapoo VT3S Max V2"),
    mouse(0x24ae_14a6, 0x24ae_46a6, "Rapoo VT3S Pro V2"),
    mouse(0x24ae_1464, 0x24ae_4664, "Rapoo VT3S V2"),
    mouse(0x24ae_1b14, 0x24ae_4b14, "Rapoo VT4 Air Max V2"),
    mouse(0x24ae_1477, 0x24ae_4677, "Rapoo VT4 Max Master V2"),
    mouse(0x24ae_1b03, 0x24ae_4b03, "Rapoo VT4 Max V2"),
    mouse(0x24ae_145b, 0x24ae_465b, "Rapoo VT4 V2"),
    mouse(0x24ae_1451, 0x24ae_4651, "Rapoo VT6"),
    mouse(0x24ae_1452, 0x24ae_4652, "Rapoo VT6 Max"),
    mouse(0x24ae_1413, 0x24ae_4613, "Rapoo VT7"),
    mouse(0x24ae_1b0e, 0x24ae_4b0e, "Rapoo VT7 Air Max V2"),
    mouse(0x24ae_1416, 0x24ae_4616, "Rapoo VT7 Max"),
    mouse(0x24ae_1470, 0x24ae_4670, "Rapoo VT7 Max Master V2"),
    mouse(0x24ae_1b05, 0x24ae_4b05, "Rapoo VT7 Max V2"),
    mouse(0x24ae_14a7, 0x24ae_46a7, "Rapoo VT7 Pro V2"),
    mouse(0x24ae_1b0f, 0x24ae_4b0f, "Rapoo VT7S Air Max V2"),
    mouse(0x24ae_1471, 0x24ae_4671, "Rapoo VT7S Max Master V2"),
    mouse(0x24ae_1b02, 0x24ae_4b02, "Rapoo VT7S Max V2"),
    mouse(0x24ae_14a8, 0x24ae_46a8, "Rapoo VT7S Pro V2"),
    mouse(0x24ae_1459, 0x24ae_4659, "Rapoo VT7S V2"),
    mouse(0x24ae_1b15, 0x24ae_4b15, "Rapoo VT8 Air Max V2"),
    mouse(0x24ae_1478, 0x24ae_4678, "Rapoo VT8 Max Master V2"),
    mouse(0x24ae_1b0b, 0x24ae_4b0b, "Rapoo VT8 Max V2"),
    mouse(0x24ae_146c, 0x24ae_466c, "Rapoo VT8 V2"),
    mouse(0x24ae_1414, 0x24ae_4614, "Rapoo VT9"),
    mouse(0x24ae_1b10, 0x24ae_4b10, "Rapoo VT9 Air Max V2"),
    mouse(0x24ae_1418, 0x24ae_4618, "Rapoo VT9 Max"),
    mouse(0x24ae_1473, 0x24ae_4673, "Rapoo VT9 Max Master V2"),
    mouse(0x24ae_1b08, 0x24ae_4b08, "Rapoo VT9 Max V2"),
    mouse(0x24ae_14a9, 0x24ae_46a9, "Rapoo VT9 Pro V2"),
    mouse(0x24ae_1466, 0x24ae_4666, "Rapoo VT9 V2"),
    mouse(0x24ae_1b11, 0x24ae_4b11, "Rapoo VT9S Air Max V2"),
    mouse(0x24ae_1b01, 0x24ae_4b01, "Rapoo VT9S Max V2"),
    mouse(0x24ae_14aa, 0x24ae_46aa, "Rapoo VT9S Pro V2"),
    mouse(0x24ae_1453, 0x24ae_4653, "Rapoo VT9S V2"),
    mouse(0x24ae_1200, 0, "Rapoo VT9 Air"),
    mouse(0x24ae_1205, 0x24ae_4405, "Rapoo VT9 Pro"),
    mouse(0x24ae_1211, 0, "Rapoo VT9 Pro"),
    mouse(0x24ae_185a, 0x24ae_418a, "Rapoo VT9 Pro"),
    mouse(0x24ae_1601, 0, "Rapoo VT9 Pro 4K"),
    mouse(0x24ae_1215, 0x24ae_4415, "Rapoo VT3 Pro"),
    mouse(0x24ae_1244, 0, "Rapoo VT3 Pro Max"),
    mouse(0x24ae_1230, 0, "Rapoo VT1 Pro"),
    mouse(0x24ae_1233, 0x24ae_4433, "Rapoo VT1 Pro Max"),
    mouse(0x24ae_184b, 0, "Rapoo VT960 Pro"),
    mouse(0x24ae_1870, 0, "Rapoo MT760"),
];

/// The keyboards of Rapoo have the same collection with 24 bytes.
fn news_channel(c: &Collection) -> bool {
    (c.caps.page, c.caps.usage) == (0xff00, 0x0002) && matches!(c.caps.input, 7 | 13 | 16 | 19)
}

struct News {
    level: u8,
    charging: bool,
    /// Number of the mouse on its cable, if it says it.
    mouse: Option<u16>,
}

fn news(report: &[u8]) -> Option<News> {
    let (state, level, mouse) = match report {
        [0x07, link, _, _, _, _, _, state, level, rest @ ..] if link & 0x0f <= 2 => {
            let mouse = rest.get(4..6).map(|n| u16::from_le_bytes([n[0], n[1]])).filter(|n| *n != 0);
            (*state, *level, mouse)
        }
        [0xbb, 0xb0, _, _, _, state, level, ..] => (*state, *level, None),
        _ => return None,
    };
    let charging = match state {
        0 | 1 => false, // some of the new ones say 0 on battery
        2 | 3 => true,
        _ => return None,
    };
    // Just after changing between cable and battery it says 0 or 1, and 127 while an old one charges.
    let lowest = if state == 1 { 1 } else { 2 };
    (lowest..=100).contains(&level).then_some(News { level, charging, mouse })
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let heard = device.overheard(news_channel, Duration::from_millis(3_000), |r| news(r).is_some());
    let last = heard.iter().rev().find_map(|r| news(r));
    let known = mice::known(MICE, device);
    let wired = known.as_ref().is_some_and(|r| r.wired);
    let behind = last.as_ref().and_then(|n| n.mouse).and_then(|number| mice::paired(MICE, (VENDOR as u32) << 16 | number as u32));
    let reading = behind.map(|r| r.wired(wired)).or(known).unwrap_or_else(|| mice::unknown(device, "Rapoo"));
    vec![match last {
        Some(news) => reading.level(news.level).power(mice::power(news.charging, news.level)),
        None => reading,
    }]
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{Caps, fake, fake::Step::*};
    use crate::model::Power;

    fn news_caps(input: u16) -> Caps {
        Caps { page: 0xff00, usage: 0x0002, input, output: input, feature: 0 }
    }

    const POINTER: Caps = Caps { page: 0x0001, usage: 0x0002, input: 8, output: 0, feature: 0 };

    fn said(product: u16, input: u16, frames: &[&str]) -> Reading {
        let steps: Vec<_> = frames.iter().map(|f| Input(hex(f))).collect();
        let device = fake::device_with(VENDOR, product, &[POINTER, news_caps(input)], &steps);
        assert!((DRIVER.supports)(&device));
        read(&device).remove(0)
    }

    /// Reports captured by the owners of each mouse.
    #[test]
    fn reads_real_mice() {
        let vt3 = said(0x1417, 19, &["07 20 03 20 03 20 03 01 19 00 04 84 00 17 46 00 02 03 bc"]);
        assert_eq!((vt3.level, vt3.power, vt3.id.as_str()), (Some(25), Power::OnBattery, "24ae:1417"));
        let cable = said(0x4617, 19, &["07 22 03 20 03 20 03 02 19 00 04 84 00 17 46 00 02 03 00"]);
        assert_eq!((cable.level, cable.power, cable.wired, cable.id.as_str()), (Some(25), Power::Charging, true, "24ae:1417"));
        let other = said(0x1417, 19, &["07 20 00 20 03 20 03 00 4c 00 03 01 01 17 46 00 00 01 b8"]);
        assert_eq!((other.level, other.power), (Some(76), Power::OnBattery));
        let vt9 = said(0x1414, 16, &["07 10 03 40 06 40 06 01 64 00 03 01 00 14 46 01"]);
        assert_eq!((vt9.level, vt9.name.as_str()), (Some(100), "Rapoo VT9"));
        let old = said(0x185a, 7, &["bb b0 42 40 06 01 15"]);
        assert_eq!((old.level, old.name.as_str()), (Some(21), "Rapoo VT9 Pro"));
        assert_eq!(said(0x4433, 7, &["bb b0 71 84 03 02 5f"]).power, Power::Charging);
    }

    #[test]
    fn the_last_true_report_counts() {
        let reading = said(
            0x1464,
            19,
            &[
                "07 20 02 b0 04 b0 04 01 0a 00 03 82 00 64 46 01 02 03 b2",
                "07 20 02 b0 04 b0 04 01 09 00 03 82 00 64 46 01 02 03 b3",
                "bc 01 00 00 00 00 00",                                     // something else
                "07 22 02 b0 04 b0 04 02 01 00 03 82 00 64 46 01 02 03 00", // the switch is off
            ],
        );
        assert_eq!(reading.level, Some(9));
        for wrong in ["bb b0 71 84 03 02 7f", "bb b0 71 84 03 00 00", "bb b0 71 84 03 09 32", "bb c0 71 84 03 01 32"] {
            assert_eq!(said(0x1233, 7, &[wrong]).level, None, "{wrong}");
        }
        assert_eq!(said(0x1233, 7, &[]).level, None);
    }

    #[test]
    fn a_receiver_with_another_mouse_says_so() {
        // The receiver of a VT9 with a VT3 behind.
        let reading = said(0x1414, 16, &["07 10 03 40 06 40 06 01 32 00 03 01 00 12 46 01"]);
        assert_eq!((reading.name.as_str(), reading.id.as_str()), ("Rapoo VT3", "24ae:1412"));
        // One without that part, and one that is in no table.
        assert_eq!(said(0x1417, 13, &["07 20 03 20 03 20 03 01 19 00 04 84 00"]).level, Some(25));
        let new = said(0x1234, 16, &["07 10 03 40 06 40 06 01 32 00 03 01 00 34 42 01"]);
        assert_eq!((new.level, new.certain, new.name.as_str()), (Some(50), false, "Rapoo wireless mouse"));
    }

    #[test]
    fn only_these_mice_are_heard() {
        mice::check(MICE);
        let supports = |vendor, all: &[Caps]| (DRIVER.supports)(&fake::device_with(vendor, 0x1906, all, &[]));
        assert!(!supports(VENDOR, &[POINTER, news_caps(24)]) && !supports(VENDOR, &[news_caps(19)]));
        assert!(!supports(0x24af, &[POINTER, news_caps(19)]));
    }
}
