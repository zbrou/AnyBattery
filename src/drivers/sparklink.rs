//! SparkLink mice with periodic power announcements on report 06.
//! https://github.com/wushuai0802/myfinder-device-battery/issues/959#issuecomment-7033081184

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{Collection, HidDevice};
use crate::model::Reading;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "sparklink", supports, read };

const MICE: &[Mouse] = &[mouse(0x7768_642c, 0x7768_6d2c, "Inphic IN9 SLE")];

fn channel(c: &Collection) -> bool {
    c.interface == Some(1) && (c.caps.page, c.caps.usage, c.caps.input) == (0xffb2, 1, 64)
}

fn supports(device: &HidDevice) -> bool {
    mice::known(MICE, device).is_some() && device.collections.iter().filter(|c| channel(c)).count() == 1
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
    let reports = device.overheard(channel, Duration::from_millis(100), |_| true);
    // A handover can produce a false zero. Byte 7 indicates a cable, not necessarily charging.
    let latest = reports.iter().rev().find_map(|r| match r.as_slice() {
        [6, 0xfa, 3, 0, 0, 3, level @ 1..=100, 0..=1, ..] if r.len() == 64 => Some(*level),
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
