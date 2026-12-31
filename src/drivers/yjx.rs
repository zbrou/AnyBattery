//! Mice with unnumbered 64-byte reports on FF01:0010. A shared product number does
//! not identify a model. Never try this on the 64-byte Windows collection with ID F0.
//! https://github.com/Jstdi001/MCHOSE-Monitor/blob/6b5dbc964c373b344692f4a008852f518c57350f/docs/HID_PROTOCOL.md#L7-L36
//! https://github.com/HeyOkay/HaloBattery/issues/8
//! https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/226#issuecomment-6953046296
//! https://github.com/qu1ncky/BatteryTray/blob/87743c3283d905a00f9044efd56ad9196cd0d1ca/src/providers/ajazz_mouse.rs#L1-L22
//! https://github.com/werquess/ajazz-aj139-macos/blob/2972434c7fd96021844541f0e2dd75f358b39435/PROTOCOL.md#L7-L39
//! https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf77a3dcf62255b8d557134c2c61e344070/src/drivers/ajazz_aj139.rs#L20-L23

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Collection, HidDevice, Port};
use crate::model::{Power, Reading};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "yjx", supports, read };

const MICE: &[Mouse] = &[
    mouse(0x25aa_2012, 0, "Philips Evnia SPK9418"),
    mouse(0x3837_4245, 0x3837_418c, "MCHOSE G3 V2"),
    mouse(0xa8a5_2255, 0xa8a4_2255, ""),
    mouse(0xa8a5_2266, 0xa8a4_2266, ""),
    // https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4717
    // https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/272
    // https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83205b33097d26b7e22fb43f7fad679c5ec/src/drivers/vgn_table.inc#L71-L77
    mouse(0x391d_1a01, 0, "VGN Dragonfly 3 SE"),
    mouse(0x391d_1a03, 0, "VGN Dragonfly 3 Pro"),
    mouse(0x391d_1a09, 0, ""),
    mouse(0x391d_1a0a, 0, ""),
    mouse(0x391d_1a14, 0, ""),
    mouse(0x391d_1a16, 0, ""),
];
const PLAIN: &[u8] = &[0, 0x55, 0x30];

const LONG: &[u8] = &[0, 0x55, 0x30, 0xa5, 0x0b, 0x2e, 1, 1, 1];
const SHORT: &[u8] = &[0, 0x55, 0x30, 0xa5, 0x2e, 0x2e];
const V3: &[u8] = &[0, 0x55, 0x30, 0xa5, 0x0b, 0x0a, 1, 1, 1];

fn channel(c: &Collection) -> bool {
    let caps = c.caps;
    (caps.page, caps.usage, caps.input, caps.output) == (0xff01, 0x10, 65, 65)
}

fn supports(device: &HidDevice) -> bool {
    mice::is_mouse(device) && device.has(channel) && mice::known(MICE, device).is_some()
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(mut reading) = mice::known(MICE, device) else { return Vec::new() };
    if device.is(0x25aa, 0x2012) {
        let heard = device.overheard(channel, Duration::from_millis(170), |r| evnia(r).is_some());
        let reading = reading.unsure();
        return vec![match heard.iter().rev().find_map(|r| evnia(r)) {
            Some((level, power)) => reading.level(level).power(power),
            None => reading,
        }];
    }
    let end = Instant::now() + Duration::from_millis(850);
    let label = device.label.trim().to_ascii_lowercase();
    let mut port = device.open(Access::Talk, channel);
    let request = match (device.product, label.as_str()) {
        (0x1a03, _) => SHORT,
        (0x1a01, _) => PLAIN,
        (0x1a09 | 0x1a0a | 0x1a14 | 0x1a16, _) => {
            reading = mice::unknown(device, "VGN");
            PLAIN
        }
        (0x2255, "mchose g7 pro") => {
            reading.name = "MCHOSE G7 Pro".into();
            reading = reading.unsure();
            SHORT
        }
        (0x2255, "mchose g7") => {
            reading.name = "MCHOSE G7".into();
            LONG
        }
        (0x2255, "ajazz aj139 v2 mc" | "aj139 v2 mc") => {
            reading.name = "AJAZZ AJ139 V2 MC".into();
            SHORT
        }
        (0x2255, _) => {
            reading = reading.unsure();
            SHORT
        }
        (0x2266, "ajazz aj139p v3 max" | "aj139p v3 max") if !reading.wired => {
            reading.name = "AJAZZ AJ139P V3 MAX".into();
            reading = reading.unsure();
            V3
        }
        (0x2266, _) => {
            // A shared ID. Only the exact T520 firmware has a verified level report.
            if !port.as_mut().is_some_and(|p| t520(&mut **p, end)) {
                return Vec::new();
            }
            reading.name = "AJAZZ T520 Max".into();
            LONG
        }
        _ => LONG,
    };
    if let Some(port) = port.as_mut()
        && let Some((level, power)) = ask(&mut **port, request, end, |r| {
            if device.product == 0x2266 && r.get(5..9) != Some(&[0x0a, 1, 1, 1]) {
                return None;
            }
            battery(r, request == PLAIN)
        })
    {
        reading = reading.power(power);
        // On USB the cable can say 100 as soon as it starts charging.
        if !(level == 100
            && ((device.product == 0x2255 && reading.wired) || (device.product == 0x2266 && power == Power::Charging)))
        {
            reading = reading.level(level);
        }
    }
    vec![reading]
}

// https://github.com/HeyOkay/HaloBattery/blob/ee15d11bf5a360d84db7ef44b9a38930b18ec0fb/docs/protocols.md#L1907-L1913
fn t520(port: &mut dyn Port, end: Instant) -> bool {
    let model = [0, 0x55, 0x52, 1, 0, 0x1a];
    ask(port, &model, end, |r| {
        let [0, 0xaa, 0x52, 1, 0, 0x1a, _, _, _, count, rest @ ..] = r else { return None };
        let field = rest.get(..usize::from(*count))?;
        Some(matches!(field, b"20250830111206-T520-3395" | b"20250830111206-T520-3395\0"))
    }) == Some(true)
}

fn ask<T>(port: &mut dyn Port, request: &[u8], end: Instant, mut accept: impl FnMut(&[u8]) -> Option<T>) -> Option<T> {
    port.flush();
    let left = || end.saturating_duration_since(Instant::now());
    port.write_with_timeout(request, left().min(Duration::from_millis(400))).then_some(())?;
    hid::wait_for(port, left().min(Duration::from_millis(400)), &mut accept)
}

// A query wakes this mouse. Listen for its own power events instead.
// https://github.com/PlumWolf/philips-f1-web-driver/blob/4f193ef14c18021230ac205d7099fb43a3b8da88/docs/protocol.md#L228-L252
// https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf77a3dcf62255b8d557134c2c61e344070/src/drivers/vgn_hub.rs#L42-L44
fn evnia(report: &[u8]) -> Option<(u8, Power)> {
    match report {
        [0, 0xaa, 0xfa, _, _, _, _, _, _, 0xd0, level @ 0..=100, flag @ 0..=1, ..] => {
            Some((*level, mice::power(*flag == 1, *level)))
        }
        _ => None,
    }
}

fn battery(report: &[u8], plain: bool) -> Option<(u8, Power)> {
    match report {
        [0, start, 0x30, mark, _, _, _, _, _, level @ 1..=100, charging @ 0..=1, ..]
            if matches!((plain, *start, *mark), (true, 0xaa | 0x55, 0) | (false, 0xaa, 0xa5)) =>
        {
            Some((*level, if *charging == 1 { Power::Charging } else { Power::OnBattery }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::Caps;
    use crate::hid::fake::{self, Step, Step::*, hex};

    const POINTER: Caps = Caps { page: 1, usage: 2, input: 8, output: 0, feature: 0 };
    const DATA: Caps = Caps { page: 0xff01, usage: 0x10, input: 65, output: 65, feature: 0 };
    const G7: &str = "00 55 30 a5 0b 2e 01 01 01";
    const CHECKED: &str = "00 55 30 a5 2e 2e";

    fn run(vid: u16, pid: u16, label: &str, steps: &[Step]) -> Reading {
        let mut d = fake::device_with(vid, pid, &[POINTER, DATA], steps);
        d.label = label.into();
        assert!(supports(&d));
        let r = read(&d).remove(0);
        assert!(d.fake.as_ref().is_some_and(|s| s.left() == 0));
        r
    }

    #[test]
    fn evnia_is_never_polled() {
        let events = [
            Input(hex("00 aa fa 00 00 00 00 00 00 d0 48 00")),
            Input(hex("00 aa fa 00 00 00 00 00 00 d0 47 01")),
            Input(hex("00 aa fa 00 00 00 00 00 00 10 01 00")),
            Input(hex("00 aa fa 00 00 00 00 00 00 d0 ff 00")),
        ];
        let r = run(0x25aa, 0x2012, "", &events);
        assert_eq!((r.level, r.power, r.certain), (Some(71), Power::Charging, false));
        assert_eq!(run(0x25aa, 0x2012, "", &[]).level, None);
    }

    #[test]
    fn dragonfly_receivers_do_not_share_request_headers() {
        let plain = hex("00 55 30");
        let se = [Write(plain.clone()), Input(plain.clone()), Input(hex("00 aa 30 00 00 0a 00 00 00 61 00"))];
        let pro = [Write(hex(CHECKED)), Input(hex("00 aa 30 a5 2e 0a 00 00 00 4a 00"))];
        assert_eq!(run(0x391d, 0x1a01, "", &se).level, Some(97));
        assert_eq!(run(0x391d, 0x1a03, "", &pro).level, Some(74));
        for pid in [0x1a09, 0x1a0a, 0x1a14, 0x1a16] {
            let steps = [Write(plain.clone()), Input(hex("00 55 30 00 00 00 00 00 00 31 01"))];
            let r = run(0x391d, pid, "", &steps);
            assert_eq!((r.level, r.power, r.certain), (Some(49), Power::Charging, false));
        }
    }

    #[test]
    fn g3_keeps_one_identity_and_skips_events() {
        for (pid, flag, power) in [(0x4245, "00", Power::OnBattery), (0x418c, "01", Power::Charging)] {
            let steps = [
                Write(hex(G7)),
                Input(hex("00 aa fa a5 0b 0a 01 01 01 64 00")),
                Input(hex("00 aa 30 a5 0b 0a 01 01 01 65 00")),
                Input(hex(&format!("00 aa 30 a5 0b 0a 01 01 01 2e {flag}"))),
            ];
            let r = run(0x3837, pid, "", &steps);
            assert_eq!((&*r.id, r.level, r.power, r.wired), ("3837:4245", Some(46), power, pid == 0x418c));
        }
    }

    #[test]
    fn g7_on_battery_and_charging_from_the_owner() {
        for (frame, power) in [("0b 0a 01 01 01 2e 00", Power::OnBattery), ("3c 0a 01 01 01 2e 01", Power::Charging)] {
            let steps = [Write(hex(G7)), Input(hex(&format!("00 aa 30 a5 {frame}")))];
            let r = run(0xa8a5, 0x2255, "MCHOSE G7", &steps);
            assert_eq!((&*r.name, r.level, r.power), ("MCHOSE G7", Some(46), power));
        }
        let steps = [Write(hex(CHECKED)), Input(hex("00 aa 30 a5 00 00 00 00 00 3f 00"))];
        let pro = run(0xa8a5, 0x2255, "MCHOSE G7 Pro", &steps);
        assert_eq!((&*pro.name, pro.level), ("MCHOSE G7 Pro", Some(63)));
        let r = run(0xa8a5, 0x2255, "2.4G Wireless Receiver", &steps);
        assert!(!r.certain && !r.name.contains("G7"));
    }

    #[test]
    fn aj139_selects_one_query_and_ignores_a_configuration_echo() {
        for vid in [0xa8a5, 0xa8a4] {
            let steps = [
                Write(hex(CHECKED)),
                Input(hex("00 aa 30 ae 00 00 00 00 00 60 00")),
                Input(hex("00 aa 30 a5 00 00 00 00 00 32 01")),
            ];
            let r = run(vid, 0x2255, "AJ139 V2 MC", &steps);
            assert_eq!((&*r.id, r.level, r.wired), ("a8a5:2255", Some(50), vid == 0xa8a4));
        }
        let steps = [Write(hex(CHECKED)), Input(hex("00 aa 30 a5 00 00 00 00 00 64 01"))];
        let cable = run(0xa8a4, 0x2255, "AJ139 V2 MC", &steps);
        assert_eq!((cable.level, cable.power), (None, Power::Charging));
        let steps = [Write(hex("00 55 30 a5 0b 0a 01 01 01")), Input(hex("00 aa 30 a5 0b 0a 01 01 01 5b 01"))];
        let r = run(0xa8a5, 0x2266, "AJ139P V3 MAX", &steps);
        assert_eq!((r.certain, r.level, r.power), (false, Some(91), Power::Charging));
    }

    fn version(text: &[u8]) -> Step {
        let mut frame = hex("00 aa 52 01 00 1a 00 00 00 19");
        frame.extend(text);
        Input(frame)
    }

    #[test]
    fn t520_checks_firmware_and_battery_header() {
        let identity = Write(hex("00 55 52 01 00 1a"));
        let model = version(b"20250830111206-T520-3395");
        for (vid, payload, level) in [
            (0xa8a5, "0b 0a 01 01 01 27 00", Some(39)),
            (0xa8a4, "41 0a 01 01 01 33 01", Some(51)),
            (0xa8a4, "72 0a 01 01 01 64 01", None),
        ] {
            let steps = [
                identity.clone(),
                model.clone(),
                Write(hex(G7)),
                Input(hex("00 aa 30 a5 00 00 00 00 00 42 00")),
                Input(hex(&format!("00 aa 30 a5 {payload}"))),
            ];
            let r = run(vid, 0x2266, "", &steps);
            assert_eq!((&*r.id, r.level, r.wired), ("a8a5:2266", level, vid == 0xa8a4));
        }
        let steps = [identity, version(b"20250830111206-T520-3391")];
        let d = fake::device_with(0xa8a5, 0x2266, &[POINTER, DATA], &steps);
        assert!(read(&d).is_empty());
        assert!(d.fake.as_ref().is_some_and(|s| s.left() == 0));
    }

    #[test]
    fn no_question_for_loaders_or_numbered_reports() {
        let mut d = fake::device_with(0xa8a5, 0x2255, &[POINTER, DATA], &[]);
        d.label = "Mouse Bootloader".into();
        assert!(!supports(&d));
        let numbered = Caps { input: 64, output: 64, ..DATA };
        assert!(!supports(&fake::device_with(0xa8a5, 0x2255, &[POINTER, numbered], &[])));
        assert!(!supports(&fake::device(0xa8a5, 0x2255, DATA, &[])));
        let steps = [Write(hex(G7)), Input(hex("00 aa 30 a5 00 00 00 00 00 00 00")), Silence];
        assert_eq!(run(0x3837, 0x4245, "", &steps).level, None);
    }
}
