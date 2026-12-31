//! Glorious wireless mice and the GHS headset.
//!
//! - Model O, O-, D and D- Wireless and all the PRO ones, with the vendor number of Sinowealth
//!   (258A), are asked like the mice of [`super::drivercore`].
//! - Model I 2, O 2, D 2 and O 2 Mini Wireless (093A) cannot be asked through their receiver: they
//!   say their level on their own, every 20 to 40 seconds while they are being used, so the first
//!   one takes a while to come. Only the Model I 2 is queried on its cable.
//! - Model O3 and D3 Wireless (3794) answer in feature report 3. They have two batteries: a small
//!   one inside, which is the one Glorious shows, and the one that can be swapped.
//!
//! Sources: [mxw](https://github.com/korkje/mxw) (`src/report/battery.rs`),
//! [GloriousBatteryMonitor](https://github.com/AwesomeTy18/GloriousBatteryMonitor) (`Mice`),
//! [glorious-i2-battery](https://github.com/tvollstaedt/glorious-i2-battery) (`README.md`),
//! [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/1358) for the
//! cable of the Model I 2, [glorious-linux](https://github.com/Virel0/glorious-linux) (`v3.rs`) and
//! [omarchy-glorious-mouse](https://github.com/mattvv/omarchy-glorious-mouse) for the O3 and D3.

use super::Driver;
use super::drivercore::{self, To};
use super::mice::{self, Mouse, mouse};
use crate::hid::{Access, Bus, Caps, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "glorious", supports, read };

fn supports(device: &HidDevice) -> bool {
    if device.is(0x3794, 0xd005) {
        return device.bus == Bus::Usb && device.has(ghs_channel);
    }
    mice::known(MICE, device).is_some() && device.has(channel(device))
}

// https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/2697
fn ghs_channel(c: &Collection) -> bool {
    c.interface == Some(5) && c.caps == Caps { page: 0x0062, usage: 1, input: 64, output: 64, feature: 0 }
}

/// The headset sends its status roughly every 30 seconds. The spare level can persist even
/// with an empty bay. Only the headset's own pack is reliable.
/// https://github.com/EskimoDirka/halo/blob/9b8d120/docs/protocol.md#L23-L89
fn ghs(device: &HidDevice) -> Reading {
    static LAST: Mutex<Vec<(u32, Instant, u8)>> = Mutex::new(Vec::new());
    let reading = Reading::new(super::id(device), "Glorious GHS Wireless InfinitePlay", Kind::Headset).unsure();
    let reports = device.overheard(ghs_channel, Duration::from_millis(100), |_| true);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    last.retain(|(_, at, _)| at.elapsed() < Duration::from_secs(45));
    for r in reports.iter().rev() {
        let Some(data) = r.strip_prefix(&[0x15, 0x25, 1, 51]) else { continue };
        let Some(&level) = data.get(..51).and_then(|block| block.get(5)) else { continue };
        last.retain(|(place, _, _)| *place != device.place);
        if level <= 100 {
            last.push((device.place, Instant::now(), level));
        }
        break;
    }
    match last.iter().find(|(place, _, _)| *place == device.place) {
        Some((_, _, level)) => reading.level(*level),
        None => reading,
    }
}

const SINOWEALTH: u16 = 0x258a;
const PIXART: u16 = 0x093a;

#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x258a_2022, 0x258a_2011, "Glorious Model O Wireless"),
    mouse(0x258a_2024, 0x258a_2013, "Glorious Model O- Wireless"),
    mouse(0x258a_2023, 0x258a_2012, "Glorious Model D Wireless"),
    mouse(0x258a_2025, 0x258a_2014, "Glorious Model D- Wireless"),
    mouse(0x258a_2027, 0x258a_2015, "Glorious Model O PRO Wireless"),
    // https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf/src/drivers/glorious.rs#L28
    // The D PRO receiver uses the query in the same project's src/drivers/hitscan.rs.
    // Cable and protocol: https://github.com/djshiye/wheelguard/blob/f926b64/wheelguard/hw/models.py#L270
    mouse(0x258a_2029, 0x258a_2017, "Glorious Model D PRO Wireless"),
    mouse(0x258a_2031, 0x258a_2018, "Glorious Series One PRO Wireless"),
    mouse(0x258a_2039, 0x258a_201d, "Glorious Series 2 PRO"),
    mouse(0x258a_2033, 0x258a_2019, "Glorious Model O 2 PRO"),
    mouse(0x258a_2034, 0x258a_201a, "Glorious Model D 2 PRO"),
    mouse(0x258a_2035, 0x258a_201b, "Glorious Model O 2 PRO 4K/8KHz"),
    mouse(0x258a_2036, 0x258a_201c, "Glorious Model D 2 PRO 4K/8KHz"),
    mouse(0x093a_821d, MODEL_I2_CABLE, "Glorious Model I 2 Wireless"),
    // CORE listens on these three cables too. Do not send the I 2 query to any of them.
    // https://github.com/battery-hub/battery-hub/blob/3dbfdd4/src/main/hid/drivers/glorious-v2.js
    mouse(0x093a_822d, 0x093a_822a, "Glorious Model O 2 Wireless"),
    mouse(0x093a_824d, 0x093a_824a, "Glorious Model D 2 Wireless"),
    mouse(0x093a_826d, 0x093a_826a, "Glorious Model O 2 Mini Wireless"),
    // One receiver for both, which does not say which one it has.
    mouse(0x3794_a300, 0x3794_a312, "Glorious Model O3 / D3 Wireless"),
    mouse(0x3794_a300, 0x3794_a322, "Glorious Model O3 / D3 Wireless"),
];

const MODEL_I2_CABLE: u32 = 0x093a_821a;

/// The collection where each generation gives its level.
fn channel(device: &HidDevice) -> fn(&Collection) -> bool {
    match (device.vendor, mice::number(device)) {
        (SINOWEALTH, 0x258a_2017) => |c| c.caps == Caps { page: 0xffff, usage: 0, input: 0, output: 0, feature: 65 },
        (SINOWEALTH, _) => |c| c.caps.page >= 0xff00 && c.caps.feature == 65,
        (PIXART, MODEL_I2_CABLE) => |c| c.caps == Caps { page: 0xff00, usage: 0x0001, input: 0, output: 0, feature: 64 },
        (PIXART, _) => |c| c.caps == Caps { page: 0xff00, usage: 0xff00, input: 8, output: 0, feature: 0 },
        _ => |c| (c.caps.page, c.caps.usage) == (0xff00, 0x0001) && c.caps.feature >= 64,
    }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    if device.is(0x3794, 0xd005) {
        return vec![ghs(device)];
    }
    let Some(reading) = mice::known(MICE, device) else { return Vec::new() };
    let channel = channel(device);
    let number = mice::number(device);
    if device.vendor == PIXART && number != MODEL_I2_CABLE {
        let reading = if reading.wired { reading.unsure() } else { reading };
        let heard = device.overheard(channel, Duration::from_millis(300), |r| news(r).is_some());
        let level = heard.iter().rev().find_map(|r| news(r));
        let found = level.map(|pct| (pct, mice::power(reading.wired, pct)));
        return vec![with(reading, found)];
    }
    let reading = if matches!(number, 0x258a_2029 | 0x258a_2017) { reading.unsure() } else { reading };
    let Some(mut port) = device.open(Access::Features, channel) else { return vec![reading] };
    match device.vendor {
        SINOWEALTH => {
            // The first ones do not say on the cable that they are charging.
            let power = |(level, power)| (level, if reading.wired { mice::power(true, level) } else { power });
            let found = drivercore::battery(&mut *port, To::Mouse).map(power);
            vec![with(reading, found)]
        }
        PIXART => vec![with(reading, series_2(&mut *port))],
        _ => series_3(&mut *port, reading),
    }
}

fn with(reading: Reading, found: Option<(u8, Power)>) -> Reading {
    match found {
        Some((level, power)) => reading.level(level).power(power),
        None => reading,
    }
}

/// `06 FB level`. The byte after it goes 0, 1, 0, 1: it does not mean that it is charging, even if
/// Glorious shows it like that. Buttons and profiles arrive with another second byte.
fn news(report: &[u8]) -> Option<u8> {
    match report {
        [0x06, 0xfb, level @ 0..=100, ..] => Some(*level),
        _ => None,
    }
}

/// The question that Glorious CORE sends to a Model I 2 on its cable.
fn series_2(port: &mut dyn Port) -> Option<(u8, Power)> {
    if !port.set_feature(&[0x03, 0x08, 0xfa, 0x14]) {
        return None;
    }
    // One of these mice that does not want to answer blocks for five seconds, so only once more.
    (0..2).find_map(|_| {
        port.pause(Duration::from_millis(60));
        match port.get_feature(0x03)?.as_slice() {
            [0x03, 0x08, 0x14, level @ 0..=100, charging, ..] => Some((*level, mice::power(*charging == 1, *level))),
            _ => None,
        }
    })
}

/// `03 BB 82 length`, and for each battery its state, its percentage and its voltage: first the one
/// that can be swapped and then the one inside. A mouse that is asleep leaves an empty report.
fn series_3(port: &mut dyn Port, reading: Reading) -> Vec<Reading> {
    let mut batteries = None;
    if port.set_feature(&[0x03, 0xbb, 0x82, 0]) {
        batteries = (0..3).find_map(|_| {
            port.pause(Duration::from_millis(100));
            match port.get_short_feature(0x03, 64)?.as_slice() {
                [0x03, 0xbb, 0x82, 8..=60, state, level, _, _, inner_state, inner_level, ..] => {
                    Some([(*state, *level), (*inner_state, *inner_level)])
                }
                _ => None,
            }
        });
    }
    let [pack, inner] = batteries.unwrap_or_default().map(|(state, level)| {
        let power = match state {
            1 => Power::Charging,
            2 => Power::OnBattery,
            3 => Power::Full,
            _ => return None, // it is not there
        };
        (level <= 100).then_some((level, power))
    });
    let swappable = Reading {
        id: format!("{}:swappable", reading.id),
        name: "Glorious InfinitePlay battery".into(), // what they call the one that can be swapped
        ..reading.clone()
    };
    let dock = (!reading.wired && port.caps().feature == 64).then(|| {
        let bay = Reading::new(format!("{}:dock", reading.id), "Glorious InfinitePlay Dock", Kind::Other).unsure();
        with(bay, dock_status(port))
    });
    let mut readings = vec![with(reading, inner), with(swappable.unsure(), pack)];
    readings.extend(dock);
    readings
}

/// The A300 can report a pack in its own charging bay even while the mouse is asleep.
/// https://github.com/mattvv/omarchy-glorious-mouse/blob/b6c0cab/BarWidget.qml#L18-L25
/// https://github.com/Virel0/glorious-linux/blob/821955b/src/v3.rs#L131-L149
fn dock_status(port: &mut dyn Port) -> Option<(u8, Power)> {
    if !port.set_feature(&[3, 0xaa, 0xe2, 0]) {
        return None;
    }
    port.pause(Duration::from_millis(100));
    match port.get_short_feature(3, 64)?.as_slice() {
        [3, 0xaa, 0xe2, 4..=60, state @ 1..=2, pct @ 0..=100, _, _, ..] => {
            Some((*pct, if *state == 1 { Power::Charging } else { Power::Full }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};

    const CLASSIC: Caps = Caps { page: 0xffff, usage: 0x0000, input: 0, output: 0, feature: 65 };
    const NEWS: Caps = Caps { page: 0xff00, usage: 0xff00, input: 8, output: 0, feature: 0 };
    const SETTINGS: Caps = Caps { page: 0xff00, usage: 0x0001, input: 0, output: 0, feature: 64 };

    fn read_all(vendor: u16, product: u16, caps: &[Caps], steps: &[fake::Step]) -> Vec<Reading> {
        let device = fake::device_with(vendor, product, caps, steps);
        assert!((DRIVER.supports)(&device));
        let readings = read(&device);
        assert_eq!(device.fake.unwrap().left(), 0);
        readings
    }

    #[test]
    fn ghs_listens_for_status_and_forgets_the_level_on_a_pack_swap() {
        // CORE status payload: https://github.com/EskimoDirka/halo/blob/9b8d120/tests/halo_tests.cpp#L132-L137
        let status = hex("15 25 01 33 11 01 00 01 01 32 5c 01 01 0a 00 01 03 01 00 02 01 0a 01 02 03 01 00 02
             01 0a 01 03 03 01 00 02 01 0a 01 04 03 01 01 02 01 0a 01 05 03 01 00 02 01 00 00");
        let headset = |place, steps: &[fake::Step]| {
            let caps = Caps { page: 0x62, usage: 1, input: 64, output: 64, feature: 0 };
            let mut d = fake::device(0x3794, 0xd005, caps, steps);
            d.place = place;
            d.collections[0].interface = Some(5);
            assert!((DRIVER.supports)(&d));
            let items = read(&d);
            assert_eq!(items.len(), 1);
            assert!(!items[0].certain);
            items[0].level
        };
        let other = Input(hex("15 25 01 03 00 00 00 00 00 4b"));
        assert_eq!(headset(10, &[Input(status), other]), Some(50));
        assert_eq!(headset(11, &[Silence]), None);
        assert_eq!(headset(10, &[Input(hex("15 17 01 03 51 20 01"))]), Some(50));
        assert_eq!(headset(10, &[Input(hex("15 25 01 33 11 01 00 01 01 ff ff 01"))]), None);
        assert_eq!(headset(10, &[Silence]), None);
        assert!(!(DRIVER.supports)(&fake::device(0x3794, 0xd005, SETTINGS, &[])));
    }

    #[test]
    fn d_pro_receiver_only_uses_the_battery_page() {
        let steps = [SetFeature(hex("00 00 00 02 02 00 83")), Feature(hex("00 a1 00 02 02 00 83 00 39"))];
        let r = read_all(0x258a, 0x2029, &[CLASSIC], &steps).remove(0);
        assert_eq!((r.id.as_str(), r.level, r.certain, r.wired), ("258a:2029", Some(57), false, false));
    }

    #[test]
    fn d_pro_cable_keeps_the_receiver_identity() {
        let steps = [SetFeature(hex("00 00 00 02 02 00 83")), Feature(hex("00 a1 00 02 02 00 83 00 3c"))];
        let r = read_all(0x258a, 0x2017, &[CLASSIC], &steps).remove(0);
        assert_eq!((r.id.as_str(), r.level, r.power), ("258a:2029", Some(60), Power::Charging));
        assert!(r.wired && !r.certain);
        assert!(!(DRIVER.supports)(&fake::device(0x258a, 0x2017, SETTINGS, &[])));
    }

    #[test]
    fn other_pixart_cables_only_listen_and_keep_the_receiver_id() {
        for (cable, receiver) in [(0x822a, "093a:822d"), (0x824a, "093a:824d"), (0x826a, "093a:826d")] {
            let steps = [Input(hex("06 fb 45 00 00 00 00 00")), Input(hex("06 fb ff 01")), Input(hex("06 f6 02"))];
            let r = read_all(PIXART, cable, &[SETTINGS, NEWS], &steps).remove(0);
            assert_eq!((r.id.as_str(), r.level, r.wired, r.certain), (receiver, Some(69), true, false));
            let quiet = read_all(PIXART, cable, &[NEWS], &[Silence]).remove(0);
            assert_eq!(quiet.level, None);
            assert!(!(DRIVER.supports)(&fake::device(PIXART, cable, SETTINGS, &[])));
        }
    }

    #[test]
    fn model_o_wireless() {
        let steps = [SetFeature(hex("00 00 00 02 02 00 83")), Feature(hex("00 a1 00 02 02 00 83 00 59"))];
        let reading = read_all(0x258a, 0x2022, &[CLASSIC], &steps).remove(0);
        assert_eq!((reading.level, reading.power, reading.wired), (Some(89), Power::OnBattery, false));
        // The answer that CORE got from a Model O 2 PRO 4K/8KHz on its cable.
        let steps = [SetFeature(hex("00 00 00 02 02 00 83")), Feature(hex("00 a1 00 02 02 00 83 00 64"))];
        let reading = read_all(0x258a, 0x201b, &[CLASSIC], &steps).remove(0);
        assert_eq!((reading.level, reading.power, reading.id.as_str()), (Some(100), Power::Full, "258a:2035"));
        let steps = [SetFeature(hex("00 00 00 02 02 00 83")), Feature(hex("00 a1 00 02 02 00 83 00 2c"))];
        assert_eq!(read_all(0x258a, 0x2011, &[CLASSIC], &steps)[0].power, Power::Charging);
    }

    #[test]
    fn model_o_asleep() {
        let asleep = "00 a4 00 02 02 00 83 00 00";
        let ask = SetFeature(hex("00 00 00 02 02 00 83"));
        let steps = [ask.clone(), Feature(hex(asleep)), ask, Feature(hex(asleep))];
        assert_eq!(read_all(0x258a, 0x2022, &[CLASSIC], &steps)[0].level, None);
    }

    #[test]
    fn model_i_2_speaks_when_it_wants() {
        // Real reports: the level comes with a zero behind, and buttons are heard here too.
        let steps = [
            Input(hex("06 fb 4a 00 00 00 00 00")),
            Input(hex("06 00 00 00 00 00 00 00")),
            Input(hex("06 fb 49 01 00 00 00 00")),
            Input(hex("06 00 00 00 00 00 00 00")),
            Input(hex("06 f6 02 00 00 00 00 00")),
            Input(hex("06 f9 80 03 00 00 00 00")),
        ];
        let reading = read_all(0x093a, 0x821d, &[SETTINGS, NEWS], &steps).remove(0);
        assert_eq!((reading.level, reading.power), (Some(73), Power::OnBattery));
        let quiet = read_all(0x093a, 0x824d, &[SETTINGS, NEWS], &[Silence]).remove(0);
        assert_eq!((quiet.level, quiet.name.as_str()), (None, "Glorious Model D 2 Wireless"));
    }

    #[test]
    fn model_i_2_is_asked_on_its_cable() {
        let ask = SetFeature(hex("03 08 fa 14"));
        let steps = [ask.clone(), Feature(hex("03 08 fa 14")), Feature(hex("03 08 14 48 01"))];
        let reading = read_all(0x093a, 0x821a, &[SETTINGS, NEWS], &steps).remove(0);
        assert_eq!((reading.level, reading.power, reading.wired), (Some(72), Power::Charging, true));
        assert_eq!(reading.id, "093a:821d");
        assert_eq!(read_all(0x093a, 0x821a, &[SETTINGS], &[ask, Silence, Silence])[0].level, None);
    }

    #[test]
    fn model_o3_has_two_batteries() {
        let ask = SetFeature(hex("03 bb 82 00"));
        let dock = SetFeature(hex("03 aa e2 00"));
        let steps = [
            ask.clone(),
            Feature(hex("03 bb 82 08 02 50 0f 3c 01 4c 0f a0")),
            dock.clone(),
            Feature(hex("03 aa e2 05 01 34 0e af 00")),
        ];
        let readings = read_all(0x3794, 0xa300, &[SETTINGS], &steps);
        let [inner, pack, bay] = readings.as_slice() else { panic!("expected three battery slots") };
        assert_eq!((bay.id.as_str(), bay.level, bay.power, bay.certain), ("3794:a300:dock", Some(52), Power::Charging, false));
        assert_eq!((inner.level, inner.power, inner.id.as_str()), (Some(76), Power::Charging, "3794:a300"));
        assert_eq!((pack.level, pack.power, pack.id.as_str()), (Some(80), Power::OnBattery, "3794:a300:swappable"));
        // Without the second one, and on the cable.
        let steps = [ask.clone(), Feature(hex("03 bb 82 08 00 00 00 00 03 64 10 68"))];
        let [inner, pack] = read_all(0x3794, 0xa312, &[SETTINGS], &steps).try_into().unwrap();
        assert_eq!((inner.level, inner.power, inner.wired), (Some(100), Power::Full, true));
        assert_eq!((pack.level, pack.certain), (None, false));
        // Asleep: an empty report. The answer to another program is not for us either.
        let steps = [ask, Feature(hex("03")), Feature(hex("03 bb 80 03 01 03 03")), Feature(hex("03 bb 82 00")), dock, Silence];
        assert!(read_all(0x3794, 0xa300, &[SETTINGS], &steps).iter().all(|r| r.level.is_none()));
    }

    #[test]
    fn dock_rejects_empty_faulty_and_foreign_answers() {
        for reply in
            ["03 aa e2 05 00 64 00 00 00", "03 aa e2 05 03 2c 00 00 00", "03 bb 82 08 02 28 00 00", "03 aa e2 05 01 ff 00 00"]
        {
            let steps =
                [SetFeature(hex("03 bb 82")), Silence, Silence, Silence, SetFeature(hex("03 aa e2")), Feature(hex(reply))];
            assert!(read_all(0x3794, 0xa300, &[SETTINGS], &steps).iter().all(|r| r.level.is_none()));
        }
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let supports = |vendor, product, caps| (DRIVER.supports)(&fake::device(vendor, product, caps, &[]));
        // Mice without a battery: Model O and D, Model O Eternal, Model I 2 and O V2 on a cable.
        for (vendor, product) in
            [(0x258a, 0x0036), (0x258a, 0x0033), (0x3794, 0xa000), (0x3794, 0xa310), (0x320f, 0x831a), (0x320f, 0x823a)]
        {
            assert!(!supports(vendor, product, CLASSIC) && !supports(vendor, product, SETTINGS));
        }
        // Loaders of new firmware.
        assert!(!supports(0x3794, 0xa301, SETTINGS) && !supports(0x258a, 0x2103, CLASSIC));
        assert!(!supports(0x258a, 0x2022, NEWS) && !supports(0x093a, 0x821d, SETTINGS));
    }
}
