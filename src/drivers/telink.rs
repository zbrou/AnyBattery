//! Mice with Telink electronics and the "DeviceDriver" programs: Machenike L7, Darmoshark M3 and
//! M3S, Acer OMR404, ARDOR GAMING Fury Plus and RAKK Kaptan.
//!
//! The question is `51 06` in a feature report of 21 bytes, and the answer takes its place:
//!
//! ```text
//! bytes 4-7 vendor and product of the mouse   byte 10 link   byte 11 percentage   byte 12 1 charging
//! ```
//!
//! Of the link, the lowest three bits are 0 on the cable and 1 through the receiver, and then bit
//! 3 says if the mouse is there. The oldest receivers leave the link empty; what they know of the
//! mouse is in the answer to `51 03`.
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`machenike.cpp`, `docs/machenike.md`, `darmoshark.cpp`, `known_receivers.cpp`) and
//! [darmoshark-m3-configurator](https://github.com/Barba2k2/darmoshark-m3-configurator)
//! (`PROTOCOL.md`).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{Access, Caps, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "telink", supports: |d| mice::known(MICE, d).is_some() && d.has(control), read };

const REPORT: u8 = 0x51;
const PAIRED: u8 = 0x03;
const STATUS: u8 = 0x06;
/// The report with the macros is much longer, in the same collection.
const LENGTH: u16 = 21;

#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x248a_ff4c, 0x248a_ff4e, "Machenike L7"),
    mouse(0x248a_ff30, 0,           "Darmoshark M3"),
    mouse(0x248a_ff31, 0,           "Darmoshark M3S"),
    mouse(0x248a_ff41, 0,           "Acer OMR404"),
    mouse(0x248a_ff43, 0,           "ARDOR GAMING Fury Plus"),
    mouse(0x248a_ff4b, 0,           "RAKK Kaptan"),
];
const DARMOSHARK: &[u16] = &[0xff30, 0xff31];

fn control(c: &Collection) -> bool {
    c.caps == Caps { page: 0x008c, usage: 0x0001, input: 33, output: 33, feature: 1001 }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(reading) = mice::known(MICE, device) else { return Vec::new() };
    let wired = reading.wired;
    mice::ask(device, reading, Access::Features, control, |port| {
        if DARMOSHARK.contains(&device.product) {
            // It also takes the last level out of the way, so that it is not taken for a new one.
            let paired = ask(port, PAIRED).filter(|paired| paired[7] != 0)?;
            let status = ask(port, STATUS).filter(|status| status[4..8] == paired[3..7])?;
            return (1..=100).contains(&status[11]).then_some((status[11], Power::OnBattery));
        }
        let status = ask(port, STATUS)?;
        let (vendor, link) = (u16::from_le_bytes([status[4], status[5]]), status[10]);
        let there = link & 7 == 0 || !wired && link & 0x0f == 9;
        let (level, charging) = (status[11], status[12]);
        let right = vendor == device.vendor && there && (1..=100).contains(&level) && charging <= 1;
        right.then(|| (level, mice::power(charging == 1, level)))
    })
}

fn ask(port: &mut dyn Port, command: u8) -> Option<[u8; 13]> {
    let mut request = [0u8; LENGTH as usize];
    request[..2].copy_from_slice(&[REPORT, command]);
    if !port.set_feature(&request) {
        return None;
    }
    (0..8).find_map(|_| {
        port.pause(Duration::from_millis(30));
        let answer: [u8; 13] = port.get_short_feature(REPORT, LENGTH)?.get(..13)?.try_into().ok()?;
        // Until it is ready, the question itself is there.
        (answer[..3] == [REPORT, command, 1]).then_some(answer)
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};

    const CONTROL: Caps = Caps { page: 0x008c, usage: 0x0001, input: 33, output: 33, feature: 1001 };

    fn read_one(product: u16, steps: &[fake::Step]) -> Reading {
        let device = fake::device(0x248a, product, CONTROL, steps);
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// Captured from a Machenike L7 Arctic.
    #[test]
    fn machenike_by_air_and_by_cable() {
        let ask = SetFeature(hex("51 06"));
        let steps = [ask.clone(), Feature(hex("51 06")), Feature(hex("51 06 01 00 8a 24 4e ff 05 01 09 40 00"))];
        let reading = read_one(0xff4c, &steps);
        assert_eq!((reading.level, reading.power), (Some(64), Power::OnBattery));
        let cable = read_one(0xff4e, &[ask.clone(), Feature(hex("51 06 01 00 8a 24 4e ff 05 01 00 4a 01"))]);
        assert_eq!((cable.level, cable.power, cable.id.as_str()), (Some(74), Power::Charging, "248a:ff4c"));
        // The receiver while the mouse is on its cable, after the answer to another program.
        let steps = [
            ask.clone(),
            Feature(hex("51 05 01 00 8a 24 4e ff 05 01 09 40")),
            Feature(hex("51 06 01 00 8a 24 4e ff 05 01 01 40 01")),
        ];
        assert_eq!(read_one(0xff4c, &steps).level, None);
        let silence = [ask, Silence, Silence, Silence, Silence, Silence, Silence, Silence, Silence];
        assert_eq!(read_one(0xff43, &silence).level, None);
    }

    #[test]
    fn darmoshark_says_first_which_mouse_it_has() {
        let paired = |there: &str| Feature(hex(&format!("51 03 01 8a 24 12 ff {there} 00 00 00 00 00")));
        let steps = [
            SetFeature(hex("51 03")),
            paired("01"),
            SetFeature(hex("51 06")),
            paired("01"),
            Feature(hex("51 06 01 00 8a 24 12 ff 00 00 00 4d 00")),
        ];
        assert_eq!(read_one(0xff30, &steps).level, Some(77));
        assert_eq!(read_one(0xff30, &[SetFeature(hex("51 03")), paired("00")]).level, None);
        // The status of another mouse.
        let other = Feature(hex("51 06 01 00 8a 24 18 ff 00 00 00 4d 00"));
        assert_eq!(read_one(0xff31, &[SetFeature(hex("51 03")), paired("01"), SetFeature(hex("51 06")), other]).level, None);
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |vendor, product, caps| (DRIVER.supports)(&fake::device(vendor, product, caps, &[]));
        // Keychron has the same collection, but its own module.
        assert!(!supports(0x3434, 0xd030, CONTROL) && !supports(0x248a, 0x5b2f, CONTROL));
        assert!(!supports(0x248a, 0xff4c, Caps { feature: 33, ..CONTROL }));
    }
}
