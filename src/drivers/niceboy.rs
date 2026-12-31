//! The MW400 reports an ADC reading in response to its battery request.
//! https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83/src/drivers/niceboy.cpp#L1-L10
//! https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/317

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Collection, HidDevice};
use crate::model::{Reading, Trust};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "niceboy", supports, read };
const MICE: &[Mouse] = &[
    mouse(0x248a_fa02, 0, "Niceboy MW400"),
    // https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/425
    // https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/0b52cbf/src/drivers/niceboy.rs#L18-L31
    mouse(0x331a_502d, 0, "Genesis Zircon 660"),
    mouse(0x331a_502e, 0, "Genesis Zircon 660 Pro"),
    mouse(0x331a_503c, 0, "Genesis Zircon 500 G2"),
];

fn channel(d: &HidDevice) -> impl Fn(&Collection) -> bool {
    let interface = if d.is(0x331a, 0x503c) { 2 } else { 0 };
    move |c| {
        let caps = c.caps;
        (caps.page, caps.usage, caps.input, caps.output, caps.feature) == (1, 0, 33, 33, 0) && c.interface == Some(interface)
    }
}

fn supports(d: &HidDevice) -> bool {
    mice::known(MICE, d).is_some() && d.has(channel(d))
}

fn read(d: &HidDevice) -> Vec<Reading> {
    let Some(mouse) = mice::known(MICE, d) else { return Vec::new() };
    // The Empire Gaming RF908 uses the same receiver.
    let label = d.label.to_ascii_lowercase();
    let mouse = match (d.vendor, d.product) {
        (0x331a, 0x502d) => mouse,
        (0x331a, _) => mouse.unsure(),
        _ if label.contains("niceboy") || label.contains("mw400") => mouse,
        _ => mice::unknown(d, ""),
    };
    mice::ask(d, mouse.trust(Trust::Voltage), Access::Talk, channel(d), |port| {
        hid::ask_within(port, &[5, 0x24, 0xfa, 0x48], Duration::from_millis(550), |r| {
            let [5, _, 0xfa, 0x48, lo, hi, charging @ 0..=1, ..] = *r else { return None };
            let mv = u32::from(u16::from_le_bytes([lo, hi])) * 33 / 8;
            // A sleeping mouse returns zero. Reject impossible voltages as well.
            if !(2500..=4500).contains(&mv) {
                return None;
            }
            let thresholds = [3200, 3400, 3500, 3700, 3800, 3900, 4000, 4100, 4200];
            let level = 10 + 10 * thresholds.partition_point(|&v| v <= mv) as u8;
            Some((level, mice::power(charging == 1, level)))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{
        Caps,
        fake::{self, Step::*, hex},
    };

    const CAPS: Caps = Caps { page: 1, usage: 0, input: 33, output: 33, feature: 0 };

    #[test]
    fn zircon_660_capture_and_other_receivers() {
        for (product, interface) in [(0x502d, 0), (0x502e, 0), (0x503c, 2)] {
            let steps = [Write(hex("05 24 fa 48")), Input(hex("05 28 fa 48 08 04 00"))];
            let mut d = fake::device(0x331a, product, CAPS, &steps);
            d.collections[0].interface = Some(interface);
            assert!(supports(&d));
            let r = read(&d).remove(0);
            assert_eq!((r.level, r.certain, r.trust), (Some(100), product == 0x502d, Trust::Voltage));
            d.collections[0].interface = Some(1);
            assert!(!supports(&d));
        }
    }

    #[test]
    fn mw400_voltage_and_shared_receiver() {
        for (name, reply, level, certain) in [
            ("Niceboy MW400", "05 49 fa 48 ea 03 00", Some(90), true),
            ("Wireless Receiver", "05 49 fa 48 ea 03 00", Some(90), false),
            ("Wireless Receiver", "05 49 fa 48 00 00 00", None, false),
            ("Wireless Receiver", "05 49 fa 48 ff ff 01", None, false),
        ] {
            let steps = [Write(hex("05 24 fa 48")), Input(hex("05 49 fa 47 ea 03 00")), Input(hex(reply))];
            let mut d = fake::device(0x248a, 0xfa02, CAPS, &steps);
            d.collections[0].interface = Some(0);
            d.label = name.into();
            assert!(supports(&d));
            let r = read(&d).remove(0);
            assert_eq!((r.level, r.certain, r.trust), (level, certain, Trust::Voltage));
            d.collections[0].interface = Some(1);
            assert!(!supports(&d));
        }
    }
}
