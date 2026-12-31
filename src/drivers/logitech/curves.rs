//! From the voltage of a battery to the percentage that is left.
//!
//! Many gaming mice and headsets only know their voltage. G HUB turns it into a percentage with a
//! curve that Logitech measured for each model, and keeps it in a file for the models the user has.
//! That file is read when it is there, without opening G HUB. Otherwise a short table gives a close
//! value. There are two curves for each battery, because charging raises the voltage: with the
//! curve for normal use a mouse would jump to 100% as soon as it is plugged in.
//!
//! The tables are twelve points of the data that BlackSharp.Hardware has for each model (MPL-2.0,
//! https://github.com/Blacktempel/BlackSharp.Hardware), rounded to 5 mV. The first one is very close
//! to the curve of Linux (`hidpp20_map_battery_capacity` in hid-logitech-hidpp.c).

use crate::model::Power;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

/// Percentages for which the tables give the voltage.
const LEVELS: [u8; 12] = [0, 5, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100];

struct Battery {
    /// The products that have it, with the number they use on the air and the one of their cable.
    products: &'static [u16],
    /// Millivolts while it is in use.
    used: [u16; 12],
    /// Millivolts while it charges.
    charging: [u16; 12],
}

/// The first one is for everything that is not in the list.
const BATTERIES: &[Battery] = &[
    // G PRO Wireless, G502 LIGHTSPEED and G703 HERO.
    Battery {
        products: &[0x4079, 0x407f, 0x4086, 0xc088, 0xc08d, 0xc090],
        used: [3480, 3645, 3670, 3715, 3750, 3780, 3810, 3860, 3920, 3990, 4070, 4185],
        charging: [3270, 3785, 3930, 4000, 4040, 4080, 4120, 4165, 4195, 4200, 4200, 4200],
    },
    // G900, G903 and G903 HERO.
    Battery {
        products: &[0x4053, 0x4067, 0x4087, 0xc081, 0xc086, 0xc091],
        used: [2995, 3585, 3640, 3690, 3725, 3745, 3780, 3830, 3895, 3970, 4060, 4180],
        charging: [3380, 3750, 3780, 3850, 3880, 3900, 3930, 3975, 4040, 4115, 4195, 4200],
    },
    // G403 Wireless and G703.
    Battery {
        products: &[0x405d, 0x4070, 0xc082, 0xc087],
        used: [3210, 3665, 3680, 3730, 3760, 3780, 3815, 3870, 3940, 4005, 4095, 4190],
        charging: [3380, 3750, 3780, 3850, 3880, 3900, 3930, 3975, 4040, 4115, 4195, 4200],
    },
    // G915 and G913.
    Battery {
        products: &[0x407c, 0xc33e],
        used: [3400, 3575, 3675, 3705, 3740, 3770, 3800, 3835, 3900, 3975, 4050, 4155],
        charging: [3400, 3760, 3805, 3860, 3890, 3910, 3930, 3980, 4030, 4100, 4190, 4200],
    },
    // G915 TKL and G913 TKL.
    Battery {
        products: &[0x408e, 0xc343],
        used: [3400, 3580, 3660, 3695, 3730, 3765, 3800, 3845, 3920, 3990, 4065, 4200],
        charging: [3400, 3760, 3805, 3860, 3890, 3910, 3930, 3980, 4030, 4100, 4190, 4200],
    },
    // G533.
    Battery {
        products: &[0x0a66],
        used: [3320, 3600, 3640, 3680, 3710, 3730, 3750, 3775, 3810, 3875, 3880, 4040],
        charging: [3480, 3835, 3900, 3960, 3995, 4005, 4025, 4045, 4080, 4120, 4165, 4210],
    },
    // G933 and G935.
    Battery {
        products: &[0x0a5b, 0x0a87],
        used: [3305, 3550, 3550, 3580, 3610, 3630, 3660, 3705, 3770, 3835, 3935, 4055],
        charging: [3405, 3860, 3890, 3945, 3970, 3985, 4020, 4065, 4120, 4185, 4275, 4290],
    },
    // PRO X Wireless.
    Battery {
        products: &[0x0aba],
        used: [3295, 3425, 3550, 3660, 3705, 3735, 3760, 3790, 3840, 3915, 3995, 4100],
        charging: [3445, 3895, 3940, 4000, 4030, 4050, 4080, 4115, 4165, 4225, 4275, 4275],
    },
    // G535.
    Battery {
        products: &[0x0ac4],
        used: [3355, 3665, 3685, 3735, 3765, 3790, 3815, 3870, 3930, 3980, 4065, 4155],
        charging: [3345, 3955, 3995, 4050, 4080, 4110, 4140, 4180, 4205, 4210, 4210, 4215],
    },
    // The three G733. Each one has a different battery.
    Battery {
        products: &[0x0ab5],
        used: [3340, 3630, 3675, 3725, 3760, 3785, 3820, 3875, 3945, 4000, 4085, 4175],
        charging: [3445, 4035, 4060, 4125, 4155, 4170, 4205, 4250, 4300, 4355, 4425, 4425],
    },
    Battery {
        products: &[0x0afe],
        used: [3460, 3625, 3680, 3690, 3725, 3745, 3770, 3785, 3795, 3815, 3835, 3870],
        // Nearly flat, so here every millivolt counts.
        charging: [3706, 3946, 3990, 3992, 3993, 3994, 3994, 3995, 3996, 3997, 3998, 3998],
    },
    Battery {
        products: &[0x0b1f],
        used: [3310, 3640, 3680, 3720, 3750, 3780, 3805, 3835, 3900, 3960, 4025, 4105],
        charging: [3680, 3965, 4030, 4085, 4115, 4135, 4160, 4185, 4190, 4190, 4195, 4200],
    },
];

/// Points of millivolts and percentage, from empty to full.
type Curve = Vec<(f32, f32)>;

/// The two curves of G HUB, in use and charging, for the products that have been looked up.
type Found = Vec<(u16, [Option<Curve>; 2])>;

static OFFICIAL: Mutex<Found> = Mutex::new(Vec::new());

/// Percentage left in the battery of a product at this voltage.
pub fn percent(product: u16, power: Power, millivolts: u16) -> u8 {
    if power == Power::Full {
        return 100;
    }
    let charging = power == Power::Charging;
    let own = [product];
    let listed = BATTERIES.iter().find(|b| b.products.contains(&product));
    let level = official(product, listed.map_or(&own, |b| b.products), charging, millivolts).unwrap_or_else(|| {
        let points = listed.or(BATTERIES.first()).map_or([0; 12], |b| if charging { b.charging } else { b.used });
        read(&points.into_iter().map(f32::from).zip(LEVELS.map(f32::from)).collect(), millivolts)
    });
    // It only says that it is full when it is.
    if charging { level.min(99) } else { level }
}

/// Same, with the curve that G HUB has for one of these products.
fn official(product: u16, products: &[u16], charging: bool, millivolts: u16) -> Option<u8> {
    let mut found = OFFICIAL.lock().unwrap_or_else(PoisonError::into_inner);
    if !found.iter().any(|(known, _)| *known == product) {
        let text = official_file(products).unwrap_or_default();
        found.push((product, [parse(&text, false), parse(&text, true)]));
    }
    let (_, curves) = found.iter().find(|(known, _)| *known == product)?;
    curves.get(usize::from(charging))?.as_ref().map(|curve| read(curve, millivolts))
}

/// Look for the file in `ProgramData\LGHUB\depots\(number)\(model)`, or in its folder `battery`.
fn official_file(products: &[u16]) -> Option<String> {
    if cfg!(test) {
        return None; // the tests must give the same with and without G HUB
    }
    let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let depots = PathBuf::from(std::env::var_os("ProgramData")?).join("LGHUB").join("depots");
    let models = inside(depots).flat_map(inside);
    models.flat_map(|model| inside(model.join("battery")).chain(inside(model))).find_map(|file| {
        let name = file.file_name()?.to_str()?.to_ascii_lowercase();
        let text = (name.contains("battery") && name.ends_with(".xml")).then(|| std::fs::read_to_string(&file).ok())??;
        products.contains(&product_of(&text)?).then_some(text)
    })
}

/// The product a file is about: `<powermodel vid="0x46d" pid="0x0afe">`.
fn product_of(text: &str) -> Option<u16> {
    let tag = text.split("<powermodel").nth(1)?.split('>').next()?;
    let number = tag.split("pid=\"").nth(1)?.split('"').next()?;
    u16::from_str_radix(number.trim_start_matches("0x"), 16).ok()
}

/// The file lists "minutes, volts, mWh used" for the discharge and "volts, percent" for the charge.
fn parse(text: &str, charging: bool) -> Option<Curve> {
    let block =
        text.split(if charging { "<charging" } else { "<discharge" }).nth(1)?.split("<![CDATA[").nth(1)?.split("]]>").next()?;
    let rows = block.lines().filter_map(|line| {
        let numbers: Vec<f32> = line.split(',').map_while(|n| n.trim().parse().ok()).collect();
        match numbers[..] {
            [volts, percent] if charging => Some((volts * 1000.0, percent)),
            [_, volts, used] if !charging => Some((volts * 1000.0, used)),
            _ => None,
        }
    });
    let mut points: Curve = rows.collect();
    if !charging {
        let total = points.last()?.1;
        points.iter_mut().for_each(|(_, used)| *used = 100.0 * (1.0 - *used / total));
        points.reverse();
    }
    let sound = points.len() > 10 && points.is_sorted_by(|a, b| a.0 <= b.0 && a.1 <= b.1 + 0.01);
    sound.then_some(points)
}

/// Percentage of a curve at this voltage, in a straight line between two points.
fn read(curve: &Curve, millivolts: u16) -> u8 {
    let volts = f32::from(millivolts);
    let mut before: Option<(f32, f32)> = None;
    for &(v, p) in curve {
        if volts <= v {
            let (v0, p0) = before.unwrap_or((v - 1.0, p));
            return (p0 + (p - p0) * (volts.max(v0) - v0) / (v - v0).max(0.001)).round().clamp(0.0, 100.0) as u8;
        }
        before = Some((v, p));
    }
    before.map_or(0, |(_, p)| p.round().clamp(0.0, 100.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Power::*;

    #[test]
    fn the_tables_go_up_and_no_product_is_in_two() {
        let mut all: Vec<u16> = Vec::new();
        for battery in BATTERIES {
            assert!(battery.used.is_sorted() && battery.charging.is_sorted(), "{:04x?}", battery.products);
            all.extend(battery.products);
        }
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count);
    }

    /// Levels that users saw in G HUB. The voltage of the last two comes from the percentage that
    /// another program showed next to it, with the table of that program.
    #[test]
    fn close_to_g_hub() {
        for (product, millivolts, shown) in [
            (0x0afe, 3828, 86), // G733: ferloom/Wireless-Device-Battery-Monitor, #429 and #478
            (0x0afe, 3822, 84),
            (0x0afe, 3813, 78),
            (0x0aba, 3822, 66), // PRO X Wireless: krisgfx9/Wireless-Device-Battery-Monitor#377
            (0x4067, 3825, 59), // G903: krisgfx9/Wireless-Device-Battery-Monitor#2276
        ] {
            let level = percent(product, OnBattery, millivolts);
            assert!(level.abs_diff(shown) <= 3, "{product:04x} at {millivolts} mV: {level}, not {shown}");
        }
    }

    #[test]
    fn ends_and_unknown_products() {
        assert_eq!(percent(0x4079, OnBattery, 4_300), 100);
        assert_eq!(percent(0x4079, OnBattery, 3_810), 50);
        assert_eq!(percent(0x4079, OnBattery, 3_000), 0);
        assert_eq!(percent(0, OnBattery, 3_810), 50);
        assert_eq!(percent(0x4079, Charging, 4_300), 99);
        assert_eq!(percent(0x4079, Full, 3_000), 100);
        // The same voltage means less while it charges.
        assert!(percent(0x0aba, Charging, 4_000) < percent(0x0aba, OnBattery, 4_000));
    }

    #[test]
    fn the_official_format_gives_the_energy_left() {
        let rows: String = (0..=20).map(|i| format!("{}.0,{},{}\n", i, 4.0 - i as f32 * 0.02, i * 50)).collect();
        let charge: String = (0..=20).map(|i| format!("{},{}\n", 3.6 + i as f32 * 0.03, i * 5)).collect();
        let text = format!(
            "<!-- G HUB -->\n<powermodel vid=\"0x46d\" pid=\"0x0afe\">\n<discharge format=\"default\"><![CDATA[\n{rows}]]></discharge>\n\
             <charging format=\"default\"><![CDATA[\n{charge}]]></charging></powermodel>"
        );
        assert_eq!(product_of(&text), Some(0x0afe));
        let curve = parse(&text, false).unwrap();
        assert_eq!((read(&curve, 4_100), read(&curve, 3_800), read(&curve, 3_500)), (100, 50, 0));
        assert_eq!(read(&parse(&text, true).unwrap(), 3_900), 50);
        assert!(parse("<discharge><![CDATA[1,2]]>", false).is_none());
        assert_eq!(product_of("<powermodel>"), None);
    }
}
