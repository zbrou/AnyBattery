//! BeiYing mice with the sequence-two battery query.
//! https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83/src/drivers/eweadn.cpp#L19-L24
//! https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/471
//! https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf/src/drivers/eweadn_s9.rs#L14-L17

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{Access, Caps, Collection, HidDevice};
use crate::model::Reading;
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "beiying", supports, read };
const MICE: &[Mouse] = &[mouse(0x372e_1019, 0x372e_102a, "Royal Kludge M3")];
const CONTROL: Caps = Caps { page: 0xff00, usage: 1, input: 0, output: 0, feature: 64 };

fn channel(c: &Collection) -> bool {
    c.interface == Some(2) && c.caps == CONTROL
}

fn supports(device: &HidDevice) -> bool {
    mice::known(MICE, device).is_some() && device.has(channel)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(blank) = mice::known(MICE, device) else { return Vec::new() };
    let blank = if blank.wired { blank.unsure() } else { blank };
    mice::ask(device, blank, Access::Talk, channel, |port| {
        // Only getBasics. No separate connection check or session setup.
        let request = [3, 0x22, 0x50, 0, 2, 0x4f, 0x81];
        let reply = port.query_feature(&request, Duration::from_millis(200), Duration::from_millis(850))?;
        let [3, 0x50, 0, 1..=58, 2, 1, raw, ..] = *reply.as_slice() else { return None };
        let level = raw & 0x7f;
        (1..=100).contains(&level).then_some((level, mice::power(raw & 0x80 != 0, level)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::fake::{self, Step::*, hex};
    use crate::model::Power;

    #[test]
    fn rk_m3_reads_one_feature_on_both_connections() {
        for (pid, reply, expected) in [
            (0x1019, "03 50 00 0b 02 01 49", (Some(73), Power::OnBattery)),
            (0x102a, "03 50 00 0b 02 01 b7", (Some(55), Power::Charging)),
            (0x1019, "03 50 00 0b 02 00 49", (None, Power::OnBattery)),
            (0x1019, "03 50 00 0b 00 01 49", (None, Power::OnBattery)),
            (0x1019, "03 50 00 0b 02 01 65", (None, Power::OnBattery)),
        ] {
            let steps = [SetFeature(hex("03 22 50 00 02 4f 81")), Feature(hex(reply))];
            let mut d = fake::device(0x372e, pid, CONTROL, &steps);
            d.collections[0].interface = Some(2);
            assert!(supports(&d));
            let r = read(&d).remove(0);
            assert_eq!((r.level, r.power), expected);
            assert_eq!((r.wired, r.certain, &*r.id), (pid == 0x102a, pid == 0x1019, "372e:1019"));
            d.collections[0].caps.page = 0xff06;
            assert!(!supports(&d));
        }
    }
}
