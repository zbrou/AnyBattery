//! SparkLink mice with periodic power announcements on report 06.
//! https://github.com/wushuai0802/myfinder-device-battery/issues/959#issuecomment-7033081184

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Collection, HidDevice};
use crate::model::Reading;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "sparklink", supports, read };

// https://github.com/battery-hub/battery-hub/blob/3dbfdd4/src/main/hid/drivers/table.js#L2326-L2352
// https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83/src/drivers/pressplay_icarus.cpp#L19-L26
const MICE: &[Mouse] = &[
    mouse(0x7768_642c, 0x7768_6d2c, "Inphic IN9 SLE"),
    mouse(0x7768_6425, 0x7768_6d25, "AJAZZ AJ159 NL P"),
    mouse(0x7768_6426, 0x7768_6d26, "AJAZZ AJ159 NL"),
    mouse(0x7768_642d, 0, "AJAZZ AJ179 NL"),
    mouse(0x7768_642e, 0x7768_6d2e, "AJAZZ AJ179 NL P"),
];

// The AJ159 NL can advertise 127 bytes but only send 64.
// https://github.com/wushuai0802/myfinder-device-battery/issues/2365#issuecomment-7577895629
fn channel(product: u16) -> impl Fn(&Collection) -> bool {
    move |c| {
        let caps = c.caps;
        c.interface == Some(1)
            && (caps.page, caps.usage) == (0xffb2, 1)
            && (caps.input == 64 || (product == 0x6426 && caps.input == 127))
            && (product != 0x642e || (caps.output, caps.feature) == (64, 0))
    }
}

fn supports(device: &HidDevice) -> bool {
    mice::known(MICE, device).is_some() && device.collections.iter().filter(|c| channel(device.product)(c)).count() == 1
}

// The AJ179 NL P receiver answers the information request alone, without any setup.
// https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/1347
// https://github.com/wushuai0802/myfinder-device-battery/pull/1069
fn aj179(device: &HidDevice, blank: Reading) -> Reading {
    let Some(mut port) = device.open(Access::Talk, channel(device.product)) else { return blank };
    let reply = hid::ask_within(&mut *port, &[6, 5], Duration::from_millis(600), |r| {
        if r.len() != 64 || !r.starts_with(&[6, 5, 0x24, 0, 0, 1]) {
            return None;
        }
        if r[7..9] == [0, 0] || r[12] == 0 {
            return Some(None);
        }
        (r[9..11] != [0, 0] && r[13] <= 100 && r[14] <= 1).then_some(Some((r[13], r[14] == 1)))
    });
    match reply.flatten() {
        Some((level, charging)) => blank.level(level).power(mice::power(charging, level)),
        None => blank,
    }
}

struct Sample {
    product: u16,
    place: u32,
    time: Instant,
    level: u8,
}

fn read(device: &HidDevice) -> Vec<Reading> {
    static LAST: Mutex<Vec<Sample>> = Mutex::new(Vec::new());
    let Some(blank) = mice::known(MICE, device) else { return Vec::new() };
    if device.product == 0x642e {
        return vec![aj179(device, blank)];
    }
    let blank = match device.product {
        0x642c | 0x6d2c | 0x6426 => blank,
        _ => blank.unsure(),
    };
    let reports = device.overheard(channel(device.product), Duration::from_millis(100), |_| true);
    // A handover can produce a false zero. Byte 7 indicates a cable, not necessarily charging.
    let latest = reports.iter().rev().find_map(|r| match r.as_slice() {
        [6, 0xfa, 3, 0, 0, 3, level @ 1..=100, 0..=1, ..] if matches!(r.len(), 64 | 127) => Some(*level),
        _ => None,
    });
    let same = |s: &Sample| (s.product, s.place) == (device.product, device.place);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    last.retain(|s| s.time.elapsed() < Duration::from_secs(45) && (latest.is_none() || !same(s)));
    if let Some(level) = latest {
        last.push(Sample { product: device.product, place: device.place, time: Instant::now(), level });
    }
    match last.iter().find(|s| same(s)) {
        Some(s) => vec![blank.level(s.level)],
        None => vec![blank.unsure()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{
        Caps,
        fake::{self, Step::Input, hex},
    };

    const CAPS: Caps = Caps { page: 0xffb2, usage: 1, input: 64, output: 64, feature: 0 };

    #[test]
    fn ajazz_uses_only_spontaneous_reports_on_the_other_links() {
        for (pid, input, cable) in [
            (0x6425, 64, false),
            (0x6d25, 64, true),
            (0x6426, 127, false),
            (0x6d26, 64, true),
            (0x642d, 64, false),
            (0x6d2e, 64, true),
        ] {
            let steps = [Input(hex("06 fa 03 00 00 03 32 00"))];
            let mut d = fake::device(0x7768, pid, Caps { input, ..CAPS }, &steps);
            d.collections[0].interface = Some(1);
            assert!(supports(&d));
            let r = read(&d).remove(0);
            assert_eq!((r.level, r.wired, r.certain), (Some(50), cable, pid == 0x6426));
        }
    }

    #[test]
    fn aj179_nl_p_checks_the_link_and_the_reply_type() {
        use fake::Step::Write;
        for (linked, expected) in [(0, None), (1, Some(90))] {
            let mut reply = hex("06 05 24 00 00 01 00 2e 6d 0f 10 01 01 5a 00 00 06 02 07 00 0f 00 17 00");
            reply[12] = linked;
            let steps = [Write(hex("06 05")), Input(hex("06 05 26 00 00 01 00 2e 6d 0f 10 01 01 14 00")), Input(reply)];
            let mut d = fake::device(0x7768, 0x642e, CAPS, &steps);
            d.collections[0].interface = Some(1);
            assert!(supports(&d));
            assert_eq!(read(&d)[0].level, expected);
            d.collections.push(d.collections[0].clone());
            assert!(!supports(&d));
        }
    }

    #[test]
    fn in9_reports_on_its_own_on_both_connections() {
        mice::check(MICE);
        for (pid, packet, level, wired) in
            [(0x642c, "06 fa 03 00 00 03 5a 00", 90, false), (0x6d2c, "06 fa 03 00 00 03 64 01", 100, true)]
        {
            let steps = [
                Input(hex("06 fa 03 00 00 03 50 00")),
                Input(hex(packet)),
                Input(hex("06 fa 03 00 00 03 00 00")),
                Input(hex("06 fa 03 00 00 03 65 00")),
                Input(hex("06 fa 03 00 00 02 22 01")),
            ];
            let mut d = fake::device(0x7768, pid, CAPS, &steps);
            d.collections[0].interface = Some(1);
            assert!(supports(&d));
            let reading = read(&d).remove(0);
            assert_eq!((reading.level, reading.wired, &*reading.id), (Some(level), wired, "7768:642c"));
            assert_eq!(read(&d)[0].level, Some(level));
            d.collections[0].caps.page = 0xffb3;
            assert!(!supports(&d));
        }
    }
}
