//! HFD keyboards in ATK HUB. The reports have no ID, so Windows prepends a zero.
//! https://github.com/wushuai0802/myfinder-device-battery/issues/1001
//! https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/581
//! https://github.com/HeyOkay/HaloBattery/pull/918
//! https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf/src/drivers/atk_hub.rs#L43-L49
//! https://github.com/battery-hub/battery-hub/blob/3dbfdd4/src/main/hid/drivers/table-more.js#L233-L234

use super::polite::{self, Answer};
use super::{Driver, id_of};
use crate::hid::{self, Access, Bus, Caps, Collection, HidDevice};
use crate::model::{Kind, Power, Reading};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "hfd", supports: |d| keyboard(d).is_some(), read };
const CHANNEL: Caps = Caps { page: 0xff60, usage: 0x61, input: 33, output: 33, feature: 0 };

fn channel(c: &Collection, cable: bool) -> bool {
    c.caps == CHANNEL && (cable || c.interface == Some(3))
}

fn keyboard(d: &HidDevice) -> Option<Reading> {
    if d.vendor != 0x373b || d.bus != Bus::Usb {
        return None;
    }
    let (receiver, name) = match d.product {
        0x111f | 0x111e => (0x111f, "ATK A87 Pro"),
        0x114e | 0x114d => (0x114e, "ATK A98"),
        0x1152 => (0x1152, "ATK A98 Pro"),
        0x1231 => (0x1242, "ATK A87 Ultra"),
        _ => return None,
    };
    let cable = d.product != receiver;
    if d.collections.iter().filter(|c| channel(c, cable)).count() != 1 {
        return None;
    }
    let blank = Reading::new(id_of(d.vendor, receiver), name, Kind::Keyboard).wired(cable);
    Some(if matches!(d.product, 0x111f | 0x1152) { blank } else { blank.unsure() })
}

fn read(d: &HidDevice) -> Vec<Reading> {
    let Some(blank) = keyboard(d) else { return Vec::new() };
    let start = Instant::now();
    polite::read(d, polite::USUAL, blank.clone(), |_| {
        let Some(mut port) = d.open(Access::Talk, |c| channel(c, blank.wired)) else { return Answer::Silence };
        let Some(left) = Duration::from_millis(980).checked_sub(start.elapsed()) else { return Answer::Silence };
        let power = hid::ask_within(&mut *port, &[0, 2, 0x96, 0x24], left, |report| match report {
            [0, 2, 0x96, 0x24, n @ 1..=100, 0, ..] => Some(blank.clone().level(*n).power(Power::OnBattery)),
            // ATK HUB hides the level while charging.
            [0, 2, 0x96, 0x24, 0..=100, 1, ..] => Some(blank.clone().power(Power::Charging)),
            _ => None,
        });
        power.map_or(Answer::Silence, Answer::Is)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::fake::{self, Step::*, hex};

    #[test]
    fn one_power_request_per_keyboard() {
        for (product, level, certain, cable) in [
            (0x111f, 42, true, false),
            (0x111e, 67, false, true),
            (0x114e, 58, false, false),
            (0x114d, 32, false, true),
            (0x1152, 95, true, false),
            (0x1231, 84, false, true),
        ] {
            let steps = [
                Write(hex("00 02 96 24")),
                Input(hex("00 02 96 24 00 00")),
                Input(hex("00 02 96 24 ff 00")),
                Input(hex("00 02 96 23 30 00")),
                Input(vec![0, 2, 0x96, 0x24, level, 0]),
            ];
            let mut d = fake::device(0x373b, product, CHANNEL, &steps);
            d.collections[0].interface = Some(3);
            assert!((DRIVER.supports)(&d));
            let reading = read(&d).remove(0);
            assert_eq!((reading.level, reading.certain, reading.wired), (Some(level), certain, cable));
            d.collections[0].caps.page = 0xff59;
            assert!(!(DRIVER.supports)(&d));
        }
    }

    #[test]
    fn charging_has_no_reliable_percentage() {
        let steps = [Write(hex("00 02 96 24")), Input(hex("00 02 96 24 5f 01"))];
        let mut d = fake::device(0x373b, 0x1152, CHANNEL, &steps);
        d.place = 1;
        d.collections[0].interface = Some(3);
        let r = read(&d).remove(0);
        assert_eq!((r.level, r.power), (None, Power::Charging));
    }
}
