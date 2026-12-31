//! Mice of brands that make their own electronics, with one short question each.
//!
//! - Cooler Master MM712 and MM731: `46 81 00`, and the answer `47 81` has the mouse in byte 3, the
//!   percentage in byte 11 and whether it charges in byte 12.
//! - ZOWIE EC-CW: `A5 03` gives the voltage, the percentage and an EC. Without a mouse the voltage is
//!   zero. Other questions that start with A5 make the receiver forget its mouse, so there are none.
//! - Finalmouse UltralightX: report 4 asks for one value and report 5 answers. It knows if the mouse
//!   is there (36), if it charges (37), its percentage (38, not every version) and its voltage (5).
//!   The voltage goes up while it charges, so then it says nothing about the level.
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`coolermaster.cpp`, `zowie.cpp`, `finalmouse.cpp`),
//! [BatteryTray](https://github.com/qu1ncky/BatteryTray) (`mice_brands.rs`),
//! [coolermaster-usb-protocol](https://github.com/syntactic-spice/coolermaster-usb-protocol),
//! [zowie-battery](https://github.com/yleshchuk/zowie-battery) and
//! [HaloBattery](https://github.com/HeyOkay/HaloBattery) (`docs/protocols.md`, Finalmouse).

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Collection, HidDevice, Port};
use crate::model::{Power, Reading, Trust};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "enthusiast", supports, read };

fn supports(d: &HidDevice) -> bool {
    if d.vendor == REALTEK {
        let label = d.label.to_ascii_lowercase();
        if !mice::is_mouse(d) || !(label.contains("motospeed") || label.contains("x6") || label.trim() == "dongle 8k") {
            return false;
        }
    }
    mice::known(MICE, d).is_some() && d.has(control(d))
}

const COOLER_MASTER: u16 = 0x2516;
const ZOWIE: u16 = 0x04a5;
const FNATIC: u16 = 0x2f0e;
const HUAWEI: u16 = 0x12d1;
const REALTEK: u16 = 0x0bda;

const MICE: &[Mouse] = &[
    // One receiver for both mice, that says which one it has.
    mouse(0x2516_01b7, 0x2516_0169, "Cooler Master MM712 / MM731"),
    mouse(0x2516_01b7, 0x2516_0167, "Cooler Master MM712 / MM731"),
    mouse(0x04a5_8006, 0x04a5_8005, "ZOWIE EC-CW"),
    mouse(0x361d_0100, 0, "Finalmouse UltralightX"),
    // The cable (0204) may claim a full battery regardless of the charge.
    // https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf77a3dcf62255b8d557134c2c61e344070/src/drivers/fnatic.rs#L54-L80
    // https://github.com/HeyOkay/HaloBattery/blob/ee15d11bf5a360d84db7ef44b9a38930b18ec0fb/docs/protocols.md#L5683-L5693
    mouse(0x2f0e_0203, 0, "FNATIC BOLT"),
    // https://github.com/battery-hub/battery-hub/issues/319#issuecomment-7398931561
    // https://github.com/battery-hub/battery-hub/blob/3dbfdd419c2f8f877d85603d7d1a8f5566bf86b4/src/main/hid/drivers/table.js#L1716-L1728
    mouse(0x12d1_10db, 0, "HUAWEI CD28-S"),
    // https://github.com/wushuai0802/myfinder-device-battery/issues/3841 (report 05 on MI_01)
    // https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf/src/drivers/requested.rs#L93-L112
    mouse(0x12d1_10dd, 0, "HUAWEI CD28"),
    // https://github.com/OpenMouse-Project/mouse-protocol/pull/113
    // https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/2476
    mouse(0x0bda_ffe0, 0, "Motospeed X6"),
];

fn control(device: &HidDevice) -> fn(&Collection) -> bool {
    match device.vendor {
        // 32 bytes in the receiver and 64 on the cable.
        COOLER_MASTER => {
            |c| (c.caps.page, c.caps.usage) == (0xff0a, 0x0001) && c.caps.output >= 33 && c.interface.is_none_or(|i| i == 3)
        }
        // The newer receiver has another page.
        ZOWIE => |c| (c.caps.page >= 0xff00 || c.caps.page == 0x00ff) && (c.caps.input, c.caps.output) == (65, 65),
        REALTEK => {
            |c| c.interface == Some(4) && c.caps == hid::Caps { page: 0xffc1, usage: 1, input: 64, output: 64, feature: 0 }
        }
        HUAWEI if device.product == 0x10dd => {
            |c| c.interface == Some(1) && c.caps == hid::Caps { page: 0xffb3, usage: 1, input: 64, output: 64, feature: 0 }
        }
        HUAWEI => |c| (c.caps.page, c.caps.usage, c.caps.input, c.caps.output) == (0xffb3, 1, 64, 64),
        FNATIC => |c| c.interface == Some(1) && (c.caps.page, c.caps.usage, c.caps.input, c.caps.output) == (0xff, 1, 65, 65),
        _ => |c| (c.caps.page, c.caps.usage) == (0xff00, 0x0001) && c.caps.input >= 16 && c.caps.output >= 16,
    }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(reading) = mice::known(MICE, device) else { return Vec::new() };
    let wired = reading.wired;
    match device.vendor {
        COOLER_MASTER => {
            let found = device.open(Access::Talk, control(device)).and_then(|mut port| cooler_master(&mut *port));
            let model = match (device.product, found) {
                (0x0169, _) | (_, Some((0x50, ..))) => Some("Cooler Master MM712"),
                (0x0167, _) | (_, Some((0x70, ..))) => Some("Cooler Master MM731"),
                _ => None,
            };
            let said = model.map(|name| Reading { name: name.into(), ..reading.clone() });
            let reading = mice::remembered(reading, said);
            match found {
                Some((_, level, charging)) => vec![reading.level(level).power(mice::power(charging, level))],
                None => vec![reading],
            }
        }
        REALTEK => {
            // Some 8K receivers share the ID. Do not name a generic one after the X6.
            let label = device.label.to_ascii_lowercase();
            let reading =
                if label.contains("motospeed") || label.contains("x6") { reading.unsure() } else { mice::unknown(device, "") };
            // OpenMouse's captured B4 06 response, not the B5 command channel.
            // https://github.com/OpenMouse-Project/mouse-protocol/blob/986b85a/src/motospeed/index.ts#L78-L108
            mice::ask(device, reading, Access::Talk, control(device), |port| {
                hid::ask_within(port, &[0xb3, 6], Duration::from_millis(800), |r| {
                    if r.len() != 64 || !r.starts_with(&[0xb4, 6, 0]) || !(1..=5).contains(&r[17]) || r[5] >= r[17] {
                        return None;
                    }
                    let level = r[20] & 0x7f;
                    (level <= 100).then_some((level, mice::power(r[20] & 0x80 != 0, level)))
                })
            })
        }
        HUAWEI => mice::ask(device, reading.unsure(), Access::Talk, control(device), |port| {
            // Report 5 on the receiver. The little-endian sum covers the payload after byte 2.
            hid::ask(port, &[5, 0x20, 0, 0x1a, 6], Duration::from_millis(475), |r| match r {
                [5, _, _, 0x1a, _, _, _, 0..=0xfd, pct @ 1..=100, state @ 0..=2, ..] => {
                    let power = match state {
                        1 => Power::Charging,
                        2 => Power::Full,
                        _ => Power::OnBattery,
                    };
                    Some((*pct, power))
                }
                _ => None,
            })
        }),
        FNATIC => mice::ask(device, reading, Access::Talk, control(device), |port| {
            hid::ask(port, &[0, 0x0c], Duration::from_millis(450), |r| match r {
                [0, 0x0c, pct @ 1..=100, ..] if r.len() == 65 => Some((*pct, Power::OnBattery)),
                _ => None,
            })
        }),
        ZOWIE => mice::ask(device, reading, Access::Talk, control(device), |port| {
            let level = zowie(port)?;
            Some((level, mice::power(wired, level)))
        }),
        _ => {
            let Some(mut port) = device.open(Access::Talk, control(device)) else { return vec![reading] };
            vec![finalmouse(&mut *port, reading.clone()).unwrap_or(reading)]
        }
    }
}

/// Which mouse it is, its level and whether it charges.
fn cooler_master(port: &mut dyn Port) -> Option<(u8, u8, bool)> {
    hid::ask(port, &[0, 0x46, 0x81, 0x00], Duration::from_millis(600), |r| match r {
        [_, 0x47, 0x81, model, _, _, _, _, _, _, _, level @ 1..=100, charging, ..] => Some((*model, *level, *charging != 0)),
        _ => None,
    })
}

fn zowie(port: &mut dyn Port) -> Option<u8> {
    hid::ask(port, &[0, 0xa5, 0x03], Duration::from_millis(900), |r| match r {
        [_, low, high, level @ 0..=100, 0xec, ..] => match u16::from_le_bytes([*low, *high]) {
            0 => Some(None), // nobody there
            3_000..=4_500 => Some(Some(*level)),
            _ => None,
        },
        _ => None,
    })?
    .filter(|level| *level > 0)
}

/// Nothing when the mouse is not there.
fn finalmouse(port: &mut dyn Port, reading: Reading) -> Option<Reading> {
    let mut value = |which: u8, least: u8| {
        hid::ask(port, &[0x04, 0x02, 0x80 | which, 0x00], Duration::from_millis(300), |r| match r {
            [0x05, _, w, length @ 1..=60, first, second, ..] if w & 0x7f == which && *length >= least => Some([*first, *second]),
            _ => None,
        })
    };
    if value(36, 1)?[0] == 0 {
        return None;
    }
    let charging = value(37, 1).is_some_and(|answer| answer[0] == 1);
    if let Some([level @ 1..=100, _]) = value(38, 3) {
        return Some(reading.level(level).power(mice::power(charging, level)));
    }
    if charging {
        return Some(reading.power(Power::Charging));
    }
    let level = percent(u16::from_le_bytes(value(5, 2)?))?;
    Some(reading.level(level).trust(Trust::Voltage))
}

/// The curve of the program of Finalmouse, in seven points.
fn percent(millivolts: u16) -> Option<u8> {
    const CURVE: [(u32, u32); 7] = [(3_000, 0), (3_620, 5), (3_660, 10), (3_740, 25), (3_880, 50), (4_170, 75), (4_380, 100)];
    let v = (2_500..5_000).contains(&millivolts).then_some((millivolts as u32).clamp(3_000, 4_380))?;
    let [(v0, p0), (v1, p1)] = *CURVE.windows(2).find(|pair| v <= pair[1].0)? else { return None };
    Some((p0 + (p1 - p0) * (v - v0) / (v1 - v0)) as u8)
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{Caps, fake, fake::Step::*};

    const MASTER: Caps = Caps { page: 0xff0a, usage: 0x0001, input: 33, output: 33, feature: 0 };
    const BENQ: Caps = Caps { page: 0xff00, usage: 0x0001, input: 65, output: 65, feature: 0 };
    const FINAL: Caps = Caps { page: 0xff00, usage: 0x0001, input: 64, output: 64, feature: 0 };

    fn read_one(vendor: u16, product: u16, caps: Caps, steps: &[fake::Step]) -> Reading {
        let device = fake::device(vendor, product, caps, steps);
        assert!((DRIVER.supports)(&device));
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0);
        reading
    }

    /// Captured from an MM731 by its receiver and from an MM712 on its cable.
    #[test]
    fn cooler_master_mice() {
        let ask = Write(hex("00 46 81 00"));
        let steps =
            [ask.clone(), Input(hex("00 45 81 02 01")), Input(hex("00 47 81 70 02 00 00 0f 98 1e 00 27 00 01 00 02 ff 00 ff"))];
        let reading = read_one(0x2516, 0x01b7, MASTER, &steps);
        assert_eq!((reading.level, reading.power), (Some(39), Power::OnBattery));
        assert_eq!(reading.name, "Cooler Master MM731");
        let asleep = read_one(0x2516, 0x01b7, MASTER, &[ask.clone(), Silence]);
        assert_eq!((asleep.level, asleep.name.as_str()), (None, "Cooler Master MM731"));
        let steps = [ask, Input(hex("00 47 81 50 03 00 00 f2 9b 1e 00 2a 01 00 00 02 ff"))];
        let reading = read_one(0x2516, 0x0169, Caps { input: 65, output: 65, ..MASTER }, &steps);
        assert_eq!((reading.level, reading.power, reading.id.as_str()), (Some(42), Power::Charging, "2516:01b7"));
        assert_eq!(reading.name, "Cooler Master MM712");
    }

    #[test]
    fn zowie_mice() {
        let ask = Write(hex("00 a5 03"));
        let steps = [ask.clone(), Input(hex("00 a5 03 00 ec")), Input(hex("00 d0 0f 55 ec"))];
        assert_eq!(read_one(0x04a5, 0x8006, BENQ, &steps).level, Some(85));
        assert_eq!(read_one(0x04a5, 0x8006, BENQ, &[ask.clone(), Input(hex("00 00 00 00 ec"))]).level, None);
        let cable = read_one(0x04a5, 0x8005, BENQ, &[ask, Input(hex("00 d0 0f 55 ec"))]);
        assert_eq!((cable.power, cable.wired), (Power::Charging, true));
    }

    #[test]
    fn finalmouse_mice() {
        let ask = |which: &str| Write(hex(&format!("04 02 {which} 00")));
        let steps = [
            ask("a4"),
            Input(hex("05 03 24 01 01")),
            ask("a5"),
            Input(hex("05 03 24 01 01")), // still the one before
            Input(hex("05 03 25 01 00")),
            ask("a6"),
            Silence,
            ask("85"),
            Input(hex("05 04 05 02 28 0f")),
        ];
        let reading = read_one(0x361d, 0x0100, FINAL, &steps);
        assert_eq!((reading.level, reading.trust), (Some(50), Trust::Voltage));
        let steps = [
            ask("a4"),
            Input(hex("05 03 24 01 01")),
            ask("a5"),
            Input(hex("05 03 25 01 01")),
            ask("a6"),
            Input(hex("05 05 26 03 3c 28 0f")),
        ];
        let reading = read_one(0x361d, 0x0100, FINAL, &steps);
        assert_eq!((reading.level, reading.power, reading.trust), (Some(60), Power::Charging, Trust::Exact));
        // It charges and does not know its percentage.
        let steps = [ask("a4"), Input(hex("05 03 24 01 01")), ask("a5"), Input(hex("05 03 25 01 01")), ask("a6"), Silence];
        let reading = read_one(0x361d, 0x0100, FINAL, &steps);
        assert_eq!((reading.level, reading.power), (None, Power::Charging));
        assert_eq!(read_one(0x361d, 0x0100, FINAL, &[ask("a4"), Input(hex("05 03 24 01 00"))]).level, None);
        assert_eq!([2_000, 2_900, 3_880, 4_170, 4_400, 5_000].map(percent), [None, Some(0), Some(50), Some(75), Some(100), None]);
    }

    #[test]
    fn x6_only_reads_the_wireless_settings_report() {
        // https://github.com/OpenMouse-Project/mouse-protocol/blob/986b85a/src/motospeed/index.test.ts#L17-L35
        let mut frame = fake::hex("b4 06 00 22 22 02 90 01 20 03 b0 04 80 0c c0 12 0d 05 05 01 2e");
        let caps = Caps { page: 0xffc1, usage: 1, input: 64, output: 64, feature: 0 };
        let pointer = Caps { page: 1, usage: 2, input: 8, output: 0, feature: 0 };
        for (name, value, power) in [("Motospeed X6", 46, Power::OnBattery), ("Dongle 8K", 0xae, Power::Charging)] {
            frame[20] = value;
            let steps = [Write(fake::hex("b3 06")), Input(fake::hex("b4 06")), Input(frame.clone())];
            let mut d = fake::device_with(REALTEK, 0xffe0, &[pointer, caps], &steps);
            d.collections[1].interface = Some(4);
            d.label = name.into();
            assert!((DRIVER.supports)(&d));
            let r = read(&d).remove(0);
            assert_eq!((r.level, r.power, r.certain), (Some(46), power, false));
            assert_eq!(r.name.contains("Motospeed"), name.contains("Motospeed"));
            d.label = "Darmoshark M3 V2".into();
            assert!(!(DRIVER.supports)(&d));
            d.product = 0xfff1;
            assert!(!(DRIVER.supports)(&d));
        }
    }

    #[test]
    fn cd28_uses_report_five_on_interface_one() {
        let steps = [
            Write(fake::hex("05 20 00 1a 06")),
            Input(fake::hex("09 20 00 1a 06 00 00 00 61 00")),
            Input(fake::hex("05 20 00 1a 06 00 00 ff 61 01")),
            Input(fake::hex("05 20 00 1a 06 00 00 00 45 00")),
        ];
        let caps = Caps { page: 0xffb3, usage: 1, input: 64, output: 64, feature: 0 };
        let mut d = fake::device(HUAWEI, 0x10dd, caps, &steps);
        d.collections[0].interface = Some(1);
        assert!((DRIVER.supports)(&d));
        let r = read(&d).remove(0);
        assert_eq!((r.level, r.power, r.certain), (Some(69), Power::OnBattery, false));
        d.collections[0].caps.page = 0xffb2;
        assert!(!(DRIVER.supports)(&d));
    }

    #[test]
    fn huawei_uses_the_receivers_power_report_only() {
        let caps = Caps { page: 0xffb3, ..FINAL };
        let steps = [
            Write(fake::hex("05 20 00 1a 06")),
            Input(fake::hex("05 00 00 aa 00 00 00 00 ff 00")),
            Input(fake::hex("05 00 00 1a 00 00 00 fe 64 00")),
            Input(fake::hex("05 00 00 1a 00 00 00 00 65 00")),
            Input(fake::hex("05 00 00 1a 00 00 00 00 37 01")),
        ];
        let r = read_one(HUAWEI, 0x10db, caps, &steps);
        assert_eq!((r.level, r.power, r.certain), (Some(55), Power::Charging, false));
        assert!(!(DRIVER.supports)(&fake::device(HUAWEI, 0x10db, Caps { page: 0xffb2, ..caps }, &[])));
        assert!(!(DRIVER.supports)(&fake::device(HUAWEI, 0x10dd, caps, &[])));
    }

    #[test]
    fn bolt_uses_only_the_receivers_second_interface() {
        let caps = Caps { page: 0xff, ..BENQ };
        let steps =
            [Write(vec![0, 12]), Input(vec![0, 13, 30]), Input(vec![0, 12, 255]), Input(vec![0, 12, 0]), Input(vec![0, 12, 44])];
        let mut d = fake::device(FNATIC, 0x0203, caps, &steps);
        d.collections[0].interface = Some(0);
        assert!(!(DRIVER.supports)(&d));
        d.collections[0].interface = Some(1);
        assert!((DRIVER.supports)(&d));
        let r = read(&d).remove(0);
        assert_eq!((&*r.name, r.level), ("FNATIC BOLT", Some(44)));
        assert!(d.fake.as_ref().is_some_and(|s| s.left() == 0));
        d.product = 0x0204;
        assert!(!(DRIVER.supports)(&d));
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |vendor, product, caps| (DRIVER.supports)(&fake::device(vendor, product, caps, &[]));
        assert!(!supports(0x2516, 0x0101, MASTER) && !supports(0x04a5, 0x800a, BENQ) && !supports(0x361d, 0x0102, FINAL));
        assert!(!supports(0x2516, 0x01b7, BENQ) && !supports(0x04a5, 0x8006, MASTER));
    }
}
