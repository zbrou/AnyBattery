//! One round of questions to every device.

use crate::drivers::{self, DRIVERS};
use crate::hid;
use crate::model::{Power, Reading};
use crate::system;

/// Stack of the threads that talk to the devices. It is only set aside: Windows gives the memory as it
/// is used, about 40 KB. Without optimizing, some devices need more than 128 KB.
pub const STACK: usize = 1024 * 1024;

/// Read everything there is, except the product numbers in `skip`. Takes as long as the slowest device.
pub fn run(skip: &[String]) -> Vec<Reading> {
    #[cfg(debug_assertions)]
    if std::env::var_os("DEMO").is_some() {
        return demo();
    }
    let devices = hid::devices();
    let mut readings = Vec::new();
    std::thread::scope(|scope| {
        let mut jobs = Vec::new();
        for device in &devices {
            let via = drivers::id(device);
            if skip.contains(&via) {
                continue;
            }
            let Some(driver) = DRIVERS.iter().find(|d| (d.supports)(device)) else { continue };
            let read = move || {
                let mut readings = (driver.read)(device);
                readings.iter_mut().for_each(|r| r.via.clone_from(&via));
                readings
            };
            let job = std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, read);
            jobs.extend(job.ok());
        }
        readings.extend(system::read());
        for job in jobs {
            readings.extend(job.join().unwrap_or_default());
        }
    });
    merge(readings)
}

/// Made-up devices, to work on the panel without having them. Set the variable DEMO in a debug build.
#[cfg(debug_assertions)]
fn demo() -> Vec<Reading> {
    use crate::model::{Kind::*, Trust};
    let new = |id: &str, name: &str, kind| Reading::new(format!("demo:{id}"), name, kind);
    vec![
        new("1", "Logitech G PRO X SUPERLIGHT 2", Mouse).level(62),
        new("2", "Keychron K2 Pro", Keyboard).level(18),
        new("3", "SteelSeries Arctis Nova 7", Headset).level(75).trust(Trust::Steps).power(Power::Charging),
        new("4", "DualSense", Gamepad),
        new("5", "WH-1000XM5", Headset).level(8),
    ]
}

/// Leave one reading per physical device.
fn merge(mut readings: Vec<Reading>) -> Vec<Reading> {
    // The same device on its cable and through its receiver: the cable knows best, and one
    // that answers is always better than one that does not.
    let answering: Vec<(String, bool)> = readings.iter().filter(|r| r.level.is_some()).map(|r| (r.id.clone(), r.wired)).collect();
    let on_cable: Vec<String> = readings.iter().filter(|r| r.wired).map(|r| r.id.clone()).collect();
    readings.retain(|r| {
        let answered = |wired: bool| answering.iter().any(|(id, w)| *id == r.id && *w == wired);
        match (r.level.is_some(), r.wired) {
            (true, true) => true,
            (true, false) => !answered(true),
            (false, true) => !answered(false),
            (false, false) => !answered(true) && !answered(false) && !on_cable.contains(&r.id),
        }
    });
    // Two identical devices get different names, always in the same order.
    let mut seen: Vec<String> = Vec::new();
    for reading in &mut readings {
        let twins = seen.iter().filter(|id| **id == reading.id).count();
        seen.push(reading.id.clone());
        if twins > 0 {
            reading.id = format!("{}#{}", reading.id, twins + 1);
            reading.name = format!("{} ({})", reading.name, twins + 1);
        }
    }
    readings
}

/// Next level to show for a device that only knows its voltage, which goes up and
/// down with the load. While it is not charging the level never climbs by a little.
pub fn steady(old: u8, new: u8, power: Power) -> u8 {
    let change = new as i16 - old as i16;
    if change.abs() > 15 {
        return new;
    }
    let smooth = ((old as i16 * 2 + new as i16 + 1) / 3) as u8;
    match power {
        Power::OnBattery if change < 5 => smooth.min(old),
        Power::Charging => smooth.max(old),
        _ => smooth,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;

    fn reading(id: &str, name: &str, level: Option<u8>) -> Reading {
        Reading { level, ..Reading::new(id.into(), name, Kind::Mouse) }
    }

    #[test]
    fn a_mouse_on_its_cable_is_shown_once() {
        for (cable, receiver, expected) in
            [(Some(50), None, Some(50)), (None, Some(20), Some(20)), (Some(50), Some(49), Some(50)), (None, None, None)]
        {
            let merged = merge(vec![reading("1:1", "Viper", receiver), reading("1:1", "Viper", cable).wired(true)]);
            assert_eq!(merged.len(), 1);
            assert_eq!(merged[0].level, expected);
        }
    }

    #[test]
    fn twins_stay_apart() {
        let merged = merge(vec![reading("1:1", "Viper", Some(50)), reading("1:1", "Viper", Some(20))]);
        assert_eq!(merged[1].id, "1:1#2");
        assert_eq!(merged[1].name, "Viper (2)");
    }

    #[test]
    fn a_device_that_is_off_stays_in_the_list() {
        assert_eq!(merge(vec![reading("1:1", "Viper", None)]).len(), 1);
    }

    #[test]
    fn voltage_noise_is_hidden() {
        assert_eq!(steady(50, 52, Power::OnBattery), 50);
        assert_eq!(steady(50, 47, Power::OnBattery), 49);
        assert_eq!(steady(50, 49, Power::Charging), 50);
        assert_eq!(steady(50, 90, Power::OnBattery), 90);
        // It must be able to reach zero.
        let mut level = 6;
        for _ in 0..20 {
            level = steady(level, 0, Power::OnBattery);
        }
        assert!(level <= 1, "{level}");
    }
}
