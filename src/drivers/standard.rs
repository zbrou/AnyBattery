//! Any other USB device that keeps its battery level where the HID standard says.
//!
//! The standard has a few places for it: "battery strength" (page 0x06, usage 0x20), "absolute state
//! of charge" (0x85, 0x65) and "remaining capacity" (0x85, 0x66). Windows finds them in the
//! description that every device gives of itself, so nothing has to be known about the brand. This
//! is the last driver of the list and gets what no other one wants.
//!
//! The level is asked for with the request that Linux and BatteryHub use with every device that
//! has such a field: the report that carries it, once, and once more if it fails. These devices are
//! only shown when they give a level. Some are left alone:
//!
//! - Tablets, pens and touch screens. Asking an XP-Pen turned its vertical axis upside down
//!   (BatteryHub #232), and a pen only has a level while it is in use. So the "battery strength" of
//!   the digitizer page (0x0D, 0x3B), which only they have, is not looked for either.
//! - Power supplies. The battery of a UPS is not the one of a peripheral.
//! - Bluetooth devices. Windows already has their level.
//! - Xbox controllers, which belong to XInput.
//! - Products that are known to say nonsense.
//!
//! Sources:
//! - Linux, `drivers/hid/hid-input.c` (`hidinput_setup_battery` and its list of exceptions)
//! - BatteryHub, <https://github.com/krisgfx9/Wireless-Device-Battery-Monitor>
//!   (`src/drivers/generic.cpp` and `battery_sanity.h`)
//! - HaloBattery, <https://github.com/HeyOkay/HaloBattery/blob/main/docs/protocols.md>

use super::{Driver, id};
use crate::hid::{Access, BatteryField, Bus, HidDevice};
use crate::model::{Kind, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "standard", supports, read };

const APPLE: u16 = 0x05ac;
const STRENGTH: (u16, u16) = (0x06, 0x20);
const REMAINING_CAPACITY: (u16, u16) = (0x85, 0x66);

/// Pages of tablets, power supplies, their batteries and bar code scanners.
const PAGES_LEFT_ALONE: [u16; 4] = [0x0d, 0x84, 0x85, 0x8c];

/// Devices that declare a battery and get it wrong, or that must not be asked. Without a product,
/// all of the brand.
const LEFT_ALONE: &[(u16, Option<u16>)] = &[
    (0x04f3, None),         // Elan screens: a battery that does not exist (Linux)
    (0x05e0, Some(0x1200)), // Symbol scanner (Linux)
    (0x28bd, None),         // XP-Pen and UGEE tablets (Linux)
    (0x352f, Some(0x040e)), // MAONO PD200W: 0 % while the microphone is off (HaloBattery)
];

fn supports(device: &HidDevice) -> bool {
    device.bus == Bus::Usb
        && field(device).is_some()
        && !device.has(|c| PAGES_LEFT_ALONE.contains(&c.caps.page) || c.is_xinput())
        && !LEFT_ALONE.iter().any(|(vendor, product)| device.vendor == *vendor && product.is_none_or(|p| p == device.product))
}

/// The field to read. A feature report is made to be asked for, so it comes first.
fn field(device: &HidDevice) -> Option<BatteryField> {
    let fields = device.collections.iter().filter_map(|c| c.battery);
    // The capacity may be in other units, but then it does not go up to 100.
    fields.filter(|f| (f.page, f.usage) != REMAINING_CAPACITY || f.range == (0, 100)).max_by_key(|f| f.feature)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(field) = field(device) else { return Vec::new() };
    let name = if device.label.is_empty() { "USB device" } else { &device.label };
    let reading = Reading::new(id(device), name, kind(device)).unsure();
    // Without rights to read or write, so it works on mice and keyboards too.
    let Some(mut port) = device.open(Access::Features, |c| c.battery == Some(field)) else { return vec![reading] };
    let answer = port.battery(&field).or_else(|| {
        port.pause(Duration::from_millis(100));
        port.battery(&field)
    });
    match answer.and_then(|(value, charging)| Some((percent(device.vendor, &field, value)?, charging))) {
        Some((level, charging)) => vec![reading.level(level).charging(charging)],
        None => vec![reading],
    }
}

/// The strength goes from its lowest to its highest value, and the others are percentages. So is
/// everything from Apple, whatever it declares. A zero is not an empty battery, which could not
/// answer: it is a field that nobody fills in (BatteryHub #9).
fn percent(vendor: u16, field: &BatteryField, value: i32) -> Option<u8> {
    let (empty, full) = (field.range.0 as i64, field.range.1 as i64);
    let value = value as i64;
    let scaled = (field.page, field.usage) == STRENGTH && vendor != APPLE && empty < full;
    let level = if scaled { (value - empty) * 100 / (full - empty) } else { value };
    u8::try_from(level).ok().filter(|level| (1..=100).contains(level))
}

/// What it calls itself, or else the collections it has.
fn kind(device: &HidDevice) -> Kind {
    let has = |page: u16, usages: &[u16]| device.has(|c| c.caps.page == page && usages.contains(&c.caps.usage));
    match Kind::guess(&device.label) {
        Kind::Other if has(0x01, &[0x04, 0x05]) => Kind::Gamepad,
        Kind::Other if has(0x01, &[0x02]) => Kind::Mouse,
        Kind::Other if has(0x01, &[0x06, 0x07]) => Kind::Keyboard,
        Kind::Other if has(0x0b, &[0x01, 0x04, 0x05]) => Kind::Headset, // telephony
        kind => kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::Caps;
    use crate::hid::fake::{self, Step, Step::*};
    use crate::model::Power;

    const MOUSE: Caps = Caps { page: 1, usage: 2, input: 8, output: 0, feature: 0 };
    const VENDOR: Caps = Caps { page: 0xff00, usage: 1, input: 3, output: 0, feature: 3 };

    fn declared(page: u16, usage: u16, feature: bool, full: i32) -> BatteryField {
        BatteryField { page, usage, report: 5, feature, range: (0, full), link: 0 }
    }

    /// A mouse with a second collection that has the field.
    fn device(field: BatteryField, steps: &[Step]) -> HidDevice {
        let mut device = fake::device_with(0x1234, 0x5678, &[MOUSE, VENDOR], steps);
        device.collections[1].battery = Some(field);
        device
    }

    fn level(field: BatteryField, steps: &[Step]) -> Option<u8> {
        let device = device(field, steps);
        assert!(supports(&device));
        read(&device)[0].level
    }

    #[test]
    fn asks_for_the_report_that_has_the_level() {
        let strength = |feature, full| declared(0x06, 0x20, feature, full);
        assert_eq!(level(strength(true, 100), &[Feature(vec![5, 80])]), Some(80));
        assert_eq!(level(strength(true, 255), &[Feature(vec![5, 128])]), Some(50));
        assert_eq!(level(strength(false, 4), &[Input(vec![5, 3])]), Some(75));
        // The state of charge is a percentage whatever its limits.
        assert_eq!(level(declared(0x85, 0x65, false, 255), &[Input(vec![5, 80])]), Some(80));
        // It fails once.
        assert_eq!(level(strength(false, 100), &[Silence, Input(vec![5, 66])]), Some(66));
        assert_eq!(level(strength(false, 100), &[Silence, Silence]), None);
    }

    #[test]
    fn is_shown_only_with_a_level() {
        let reading = |steps: &[Step]| read(&device(declared(0x85, 0x65, true, 100), steps)).remove(0);
        let charging = reading(&[Feature(vec![5, 40, 1])]);
        assert_eq!((charging.level, charging.power, charging.kind), (Some(40), Power::Charging, Kind::Mouse));
        for steps in [[Feature(vec![5, 0]), Silence], [Feature(vec![5, 101]), Silence], [Silence, Silence]] {
            let reading = reading(&steps);
            assert_eq!((reading.level, reading.certain), (None, false));
        }
    }

    #[test]
    fn apple_sends_a_percentage_whatever_it_declares() {
        let field = declared(0x06, 0x20, false, 255);
        assert_eq!(percent(APPLE, &field, 80), Some(80));
        assert_eq!(percent(0x1234, &field, 255), Some(100));
        assert_eq!(percent(APPLE, &field, 200), None);
    }

    #[test]
    fn a_feature_report_is_better() {
        let mut both = device(declared(0x06, 0x20, true, 100), &[]);
        both.collections[0].battery = Some(declared(0x06, 0x20, false, 100));
        assert!(field(&both).unwrap().feature);
        both.collections.reverse();
        assert!(field(&both).unwrap().feature);
    }

    #[test]
    fn leaves_the_rest_alone() {
        let good = device(declared(0x06, 0x20, true, 100), &[]);
        assert!(supports(&good));
        let with = |change: fn(&mut HidDevice)| {
            let mut device = good.clone();
            change(&mut device);
            supports(&device)
        };
        assert!(!with(|d| d.bus = Bus::Bluetooth));
        assert!(!with(|d| d.collections[1].battery = None));
        assert!(!with(|d| d.collections[0].caps.page = 0x0d)); // a tablet
        assert!(!with(|d| d.collections[0].caps.page = 0x84)); // a UPS
        assert!(!with(|d| d.vendor = 0x28bd));
        assert!(!with(|d| (d.vendor, d.product) = (0x352f, 0x040e)));
        assert!(with(|d| (d.vendor, d.product) = (0x352f, 0x0001)));
        // Capacity in milliamperes per hour.
        assert!(!supports(&device(declared(0x85, 0x66, true, 1_000), &[])));
        assert!(supports(&device(declared(0x85, 0x66, true, 100), &[])));
    }
}
