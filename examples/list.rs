//! Lists the HID devices of this computer and the driver that takes care of each one.
//!
//!     cargo run --example list            only looks, asks nothing to the devices
//!     cargo run --example list -- read    asks each supported device for its battery

use anybattery::drivers::DRIVERS;
use std::time::Instant;

fn main() {
    let read = std::env::args().any(|a| a == "read");
    let start = Instant::now();
    let devices = anybattery::hid::devices();
    println!("{} devices in {:.1?}\n", devices.len(), start.elapsed());
    for device in devices {
        let driver = DRIVERS.iter().find(|d| (d.supports)(&device));
        let name = driver.map_or("-", |d| d.name);
        println!("{:04x}:{:04x} {:?}  {}  driver: {name}", device.vendor, device.product, device.bus, device.label);
        for c in &device.collections {
            let caps = c.caps;
            println!(
                "    mi {:?} page {:04x} usage {:04x} in {} out {} feature {}",
                c.interface, caps.page, caps.usage, caps.input, caps.output, caps.feature
            );
        }
        if let Some(driver) = driver.filter(|_| read) {
            let start = Instant::now();
            for reading in (driver.read)(&device) {
                println!("    {:?}", reading);
            }
            println!("    took {:.1?}", start.elapsed());
        }
    }
}
