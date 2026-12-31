//! Description of the connected devices, for people who ask for support of a new one.
//!
//! It never includes serial numbers, bluetooth addresses, names given by the user or
//! anything else that says who they are.

use crate::drivers::DRIVERS;
use crate::hid::{Bus, HidDevice};
use crate::{brand, win};
use std::fmt::Write;

/// Asks each device once more, to add how it answered.
pub fn create(devices: &[HidDevice]) -> String {
    let mut text = format!("{} {} · Windows {}\n", brand::NAME, brand::VERSION, win::build());
    for device in devices {
        if device.bus == Bus::Virtual {
            continue;
        }
        // Bluetooth names are often "Ana's headphones".
        let label = if device.bus == Bus::Usb { device.label.as_str() } else { "(bluetooth)" };
        _ = writeln!(text, "\n{:04x}:{:04x} {label} · release {:04x}", device.vendor, device.product, device.release);
        for collection in &device.collections {
            let c = collection.caps;
            let interface = collection.interface.map_or("-".to_string(), |i| i.to_string());
            _ = writeln!(
                text,
                "  mi {interface}  page {:04x} usage {:04x}  in {} out {} feature {}",
                c.page, c.usage, c.input, c.output, c.feature
            );
        }
        if let Some(driver) = DRIVERS.iter().find(|d| (d.supports)(device)) {
            let readings = (driver.read)(device);
            let levels: Vec<String> = readings
                .iter()
                .map(|r| r.level.map_or("no answer".into(), |l| format!("{l} % {:?} {:?}", r.power, r.trust)))
                .collect();
            _ = writeln!(
                text,
                "  driver {}: {}",
                driver.name,
                if levels.is_empty() { "nothing".into() } else { levels.join(", ") }
            );
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use crate::hid::{Bus, Caps, fake};

    /// Tests never talk to the real devices of whoever runs them.
    #[test]
    fn says_what_a_device_is_and_not_whose() {
        let caps = Caps { page: 0xff00, usage: 1, input: 65, output: 65, feature: 0 };
        let mut usb = fake::device(0x1234, 0x5678, caps, &[]);
        usb.label = "Gaming Mouse".into();
        let mut bluetooth = fake::device(0x1234, 0x0001, caps, &[]);
        (bluetooth.bus, bluetooth.label) = (Bus::Bluetooth, "Ana's headphones".into());
        let text = super::create(&[usb, bluetooth]);
        assert!(
            text.contains("1234:5678 Gaming Mouse") && text.contains("page ff00 usage 0001  in 65 out 65 feature 0"),
            "{text}"
        );
        assert!(!text.contains("Ana"), "{text}");
    }
}
