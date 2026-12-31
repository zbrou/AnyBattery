//! Keyboards on the receiver of Semico: Attack Shark X98, AJAZZ AK820 Max Plus and LANGTU T98.
//!
//! 64 bytes without report number on FF02:0002. The question is `AA 55 CC 33 0E`, and the answer
//! repeats it with the level and a state: 0 is off, 1 to 3 is on. The state is the same while it
//! charges. A level of FF is "not known", when the cable goes in or out. Some tell all this by
//! themselves every few seconds. With the cable in, the level is some 10 points too high.
//!
//! Sources: shrey715/openajazz (PROTOCOL.md), AkashPanja/Kraber, krisgfx9/Wireless-Device-Battery-Monitor
//! (drivers/semico.cpp, measured on an X98), evren-oct/vigil-watt (docs/hardware/devices/langtu.md).

use super::polite::{self, Answer};
use super::{Driver, id_of};
use crate::hid::{self, Access, Bus, Collection, HidDevice};
use crate::model::{Kind, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "semico", supports, read };

const SEMICO: u16 = 0x1a2c;
const RECEIVER: u16 = 0x8fff;
/// The same keyboards with the cable in.
const CABLES: &[(u16, &str)] = &[(0xa034, "Attack Shark X98"), (0xa036, "AJAZZ AK820 Max Plus")];

fn cable(device: &HidDevice) -> Option<&'static str> {
    CABLES.iter().find(|(product, _)| *product == device.product).map(|(_, name)| *name)
}

fn talks(c: &Collection) -> bool {
    c.caps.page == 0xff02 && c.caps.usage == 2 && (c.caps.input, c.caps.output, c.caps.feature) == (65, 65, 0)
}

fn supports(device: &HidDevice) -> bool {
    let known = device.product == RECEIVER || cable(device).is_some();
    device.vendor == SEMICO && known && device.bus == Bus::Usb && device.has(talks)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let name = cable(device);
    let blank = Reading::new(id_of(SEMICO, RECEIVER), name.unwrap_or(polite::ANY), Kind::Keyboard);
    let blank = blank.wired(name.is_some()).unsure();
    polite::read(device, polite::USUAL, blank.clone(), |_| {
        let Some(mut port) = device.open(Access::Talk, talks) else { return Answer::Off };
        let accept = |answer: &[u8]| match answer {
            [0, 0xaa, 0x55, 0xcc, 0x33, 0x0e, level @ 1..=100, 1..=3, ..] => Some(*level),
            _ => None,
        };
        match hid::ask(&mut *port, &[0, 0xaa, 0x55, 0xcc, 0x33, 0x0e], Duration::from_millis(600), accept) {
            Some(level) => Answer::Is(blank.level(level)),
            None => Answer::Silence,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*, fake::hex};

    const CAPS: Caps = Caps { page: 0xff02, usage: 2, input: 65, output: 65, feature: 0 };
    const QUESTION: &str = "00 aa 55 cc 33 0e";

    fn device(product: u16, steps: &[Step]) -> HidDevice {
        fake::device(SEMICO, product, CAPS, steps)
    }

    /// Reports of a T98 when the cable goes in, and of an X98.
    #[test]
    fn reads_real_keyboards() {
        let steps = [
            Write(hex(QUESTION)),
            Input(hex(QUESTION)), // it comes back
            Input(hex("00 aa 55 cc 33 0e ff 01")),
            Input(hex("00 aa 55 cc 33 0e 4e 01")),
        ];
        let reading = &read(&device(RECEIVER, &steps))[0];
        assert_eq!((reading.level, reading.wired, reading.certain), (Some(78), false, false));
        let reading = &read(&device(0xa034, &[Write(hex(QUESTION)), Input(hex("00 aa 55 cc 33 0e 60 01"))]))[0];
        assert_eq!(
            (&*reading.id, &*reading.name, reading.level, reading.wired),
            ("1a2c:8fff", "Attack Shark X98", Some(96), true)
        );
    }

    #[test]
    fn one_that_is_off_has_no_level() {
        for answer in [Silence, Input(hex("00 aa 55 cc 33 0e 32 00")), Input(hex("00 aa 55 cc 33 0f 32 01"))] {
            assert_eq!(read(&device(RECEIVER, &[Write(hex(QUESTION)), answer]))[0].level, None);
        }
    }

    #[test]
    fn asks_only_these() {
        assert!(supports(&device(RECEIVER, &[])));
        assert!(CABLES.iter().all(|(product, _)| supports(&device(*product, &[]))));
        assert!(!supports(&device(0x7fff, &[])));
        assert!(!supports(&fake::device(SEMICO, RECEIVER, Caps { input: 8, output: 8, ..CAPS }, &[])));
        assert!(!supports(&fake::device(0x320f, 0x504a, CAPS, &[])));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..device(RECEIVER, &[]) }));
    }
}
