//! INCOTT mice (G23, G24, Ghero, Zero 29 and 39), with a receiver of PixArt.
//!
//! They tell their level on their own while they are being used, in input report 9, and nothing has
//! to be asked. The first byte after the number is the percentage, with the highest bit set while
//! it charges. The receivers of 1000 Hz have older firmware, which says first if it charges and
//! then the percentage.
//!
//! Sources: [OpenMouse](https://github.com/OpenMouse-Project/mouse-protocol)
//! (`captures/incott-8k-wireless`) and
//! [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) (`incott_protocol.h`).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{Collection, HidDevice};
use crate::model::Reading;
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "incott", supports: |d| mice::known(MICE, d).is_some() && d.has(news_channel), read };

const MICE: &[Mouse] = &[mouse(0x093a_522c, 0x093a_622c, "INCOTT wireless mouse")];

fn news_channel(c: &Collection) -> bool {
    (c.caps.page, c.caps.usage) == (0xff05, 0x0001) && c.caps.input >= 8
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(reading) = mice::known(MICE, device) else { return Vec::new() };
    let heard = device.overheard(news_channel, Duration::from_millis(1_500), |r| news(r).is_some());
    vec![match heard.iter().rev().find_map(|r| news(r)) {
        Some((level, charging)) => reading.level(level).power(mice::power(charging, level)),
        None => reading,
    }]
}

fn news(report: &[u8]) -> Option<(u8, bool)> {
    match report {
        // Percentage zero or one could also be read here, but a mouse like that is not being used.
        [0x09, charging @ 0..=1, level @ 1..=100, 0..=5, 0..=6, _, 0, 0, ..] => Some((*level, *charging == 1)),
        [0x09, battery, rate, debounce, _, _, _, _, ..]
            if (1..=100).contains(&(battery & 0x7f)) && rate & 0x0f <= 6 && rate >> 4 <= 5 && debounce & 0x3f <= 30 =>
        {
            Some((battery & 0x7f, battery & 0x80 != 0))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{Caps, fake, fake::Step::*};
    use crate::model::Power;

    const NEWS: Caps = Caps { page: 0xff05, usage: 0x0001, input: 32, output: 0, feature: 32 };

    fn said(product: u16, frames: &[&str]) -> Reading {
        let steps: Vec<_> = frames.iter().map(|f| Input(hex(f))).collect();
        let device = fake::device(0x093a, product, NEWS, &steps);
        assert!((DRIVER.supports)(&device));
        read(&device).remove(0)
    }

    /// Captured from an 8K mouse at 95 % and charging at 97 %.
    #[test]
    fn reads_a_real_mouse() {
        let reading = said(0x522c, &["09 5f 10 04 00 0f 0f 10"]);
        assert_eq!((reading.level, reading.power), (Some(95), Power::OnBattery));
        let reading = said(0x622c, &["09 5f 10 04 00 0f 0f 10", "09 e1 10 04 00 0f 0f 10"]);
        assert_eq!((reading.level, reading.power, reading.id.as_str()), (Some(97), Power::Charging, "093a:522c"));
        // Older firmware.
        assert_eq!(said(0x522c, &["09 00 49 03 01"]).level, Some(73));
        assert_eq!(said(0x522c, &["09 01 49 03 01"]).power, Power::Charging);
    }

    #[test]
    fn other_reports_say_nothing() {
        for wrong in ["09", "09 ff 10 04 00 0f 0f 10", "09 5f ff 04 00 0f 0f 10", "08 5f 10 04 00 0f 0f 10"] {
            assert_eq!(said(0x522c, &[wrong]).level, None, "{wrong}");
        }
        assert_eq!(said(0x522c, &[]).level, None);
    }

    #[test]
    fn only_these_mice_are_heard() {
        mice::check(MICE);
        assert!(!(DRIVER.supports)(&fake::device(0x093a, 0x821d, NEWS, &[])));
        assert!(!(DRIVER.supports)(&fake::device(0x093a, 0x522c, Caps { page: 0xff00, ..NEWS }, &[])));
    }
}
