//! Keychron and Lemokey keyboards whose firmware can tell the battery.
//!
//! The firmware that Keychron ships only tells it over bluetooth, where Windows shows it. Through
//! the receiver or on the cable those keyboards say nothing (HaloBattery#331, ferloom#1021).
//! But it is open, and some owners have added a question to it: `A4`, answered with `A4`, the
//! level, two bytes of millivolts and the cable (1 charging, 2 full). The K2 HE, the K5 Max and
//! the K8 Max have one that others can use, and there is a request to add it to the real one
//! (Keychron/qmk_firmware#477). A keyboard without it is asked three times and then left alone.
//!
//! The question goes to the collection FF60:0061, of 32 bytes. On a receiver, `B2` comes first:
//! the receiver itself says how many devices it has and five bytes of each one: maker, product
//! and whether it is there.
//!
//! **The same receivers have Keychron's mice, which another driver reads. It has to be before this
//! one in the list.**
//!
//! Sources: ldkv/qmk_firmware#1 (K2 HE), krisgfx9/Wireless-Device-Battery-Monitor
//! (docs/keychron_keyboard_firmware: K5 Max and K8 Max, measured through D030 and on the cable).

use super::polite::{self, Answer};
use super::{Driver, id, id_of};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "keychron", supports, read };

const KEYCHRON: u16 = 0x3434;
const LEMOKEY: u16 = 0x362d;
/// "Keychron Link" with a USB-A plug and with a USB-C one, and the one of Lemokey.
const RECEIVERS: &[(u16, u16)] = &[(KEYCHRON, 0xd030), (KEYCHRON, 0xd031), (LEMOKEY, 0xd030)];

/// The ones that have such a firmware. Each layout has its own number.
fn model(vendor: u16, product: u16) -> Option<&'static str> {
    match (vendor, product) {
        (KEYCHRON, 0x0a50..=0x0a58) => Some("Keychron K5 Max"),
        (KEYCHRON, 0x0a80..=0x0a85) => Some("Keychron K8 Max"),
        (KEYCHRON, 0x0e20..=0x0e22) => Some("Keychron K2 HE"),
        (KEYCHRON, 0x0ea0..=0x0ea1) => Some("Keychron K10 HE"),
        _ => None,
    }
}

fn talks(c: &Collection) -> bool {
    c.caps.page == 0xff60 && c.caps.usage == 0x61 && (c.caps.input, c.caps.output, c.caps.feature) == (33, 33, 0)
}

fn is_receiver(device: &HidDevice) -> bool {
    RECEIVERS.iter().any(|(vendor, product)| device.is(*vendor, *product))
}

fn supports(device: &HidDevice) -> bool {
    (is_receiver(device) || model(device.vendor, device.product).is_some()) && device.bus == Bus::Usb && device.has(talks)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let brand = if device.vendor == LEMOKEY { "Lemokey keyboard" } else { "Keychron keyboard" };
    let blank = Reading::new(id(device), brand, Kind::Keyboard).unsure();
    polite::read(device, polite::USUAL, blank.clone(), |_| {
        let Some(mut port) = device.open(Access::Talk, talks) else { return Answer::Off };
        let port = &mut *port;
        let (vendor, product) = match is_receiver(device) {
            false => (device.vendor, device.product),
            true => match keyboard_behind(port) {
                Some(keyboard) => keyboard,
                None => return Answer::Off,
            },
        };
        // The first question can get lost while the connection wakes up.
        match battery(port).or_else(|| battery(port)) {
            Some(Some((level, power))) => {
                let name = model(vendor, product).unwrap_or(brand);
                Answer::Is(
                    Reading { id: id_of(vendor, product), name: name.into(), ..blank }
                        .level(level)
                        .power(power)
                        .wired(!is_receiver(device)),
                )
            }
            Some(None) => Answer::LeaveAlone,
            None => Answer::Mute,
        }
    })
}

/// Maker and product of the keyboard that is connected now. Mice have numbers from D000.
fn keyboard_behind(port: &mut dyn Port) -> Option<(u16, u16)> {
    let paired = hid::ask(port, &[0, 0xb2], Duration::from_millis(250), |answer| match answer {
        [0, 0xb2, devices, all @ ..] => Some(all.iter().copied().take(5 * usize::from(*devices)).collect::<Vec<u8>>()),
        _ => None,
    })?;
    paired.as_chunks().0.iter().find_map(|[v, v_high, p, p_high, there]| {
        let (vendor, product) = (u16::from_le_bytes([*v, *v_high]), u16::from_le_bytes([*p, *p_high]));
        ([KEYCHRON, LEMOKEY].contains(&vendor) && product < 0xd000 && *there != 0).then_some((vendor, product))
    })
}

/// Level and power, or nothing inside if it says that it does not know the question.
fn battery(port: &mut dyn Port) -> Option<Option<(u8, Power)>> {
    hid::ask(port, &[0, 0xa4], Duration::from_millis(300), |answer| match answer {
        [0, 0xa4, level @ 1..=100, _, _, cable @ 0..=2, ..] => {
            Some(Some((*level, [Power::OnBattery, Power::Charging, Power::Full][usize::from(*cable)])))
        }
        [0, 0xff, 0xa4, ..] | [0, 0xff, 0, ..] => Some(None),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*, fake::hex};

    const CAPS: Caps = Caps { page: 0xff60, usage: 0x61, input: 33, output: 33, feature: 0 };

    fn who() -> Step {
        Write(vec![0, 0xb2])
    }

    fn how_much() -> Step {
        Write(vec![0, 0xa4])
    }

    /// A K5 Max at 52 % and 3743 mV, which is what its owner saw, next to a mouse that is off.
    #[test]
    fn reads_a_keyboard_behind_its_receiver() {
        let steps = [
            who(),
            Input(hex("00 b2 02 34 34 33 d0 01 34 34 50 0a 01")),
            how_much(),
            Silence,
            how_much(),
            Input(hex("00 a4 34 9f 0e 00 04 00")),
        ];
        let reading = &read(&fake::device(KEYCHRON, 0xd030, CAPS, &steps))[0];
        assert_eq!((&*reading.id, &*reading.name, reading.level), ("3434:0a50", "Keychron K5 Max", Some(52)));
        assert_eq!((reading.power, reading.wired), (Power::OnBattery, false));
        // The same one on its cable.
        let device = fake::device(KEYCHRON, 0x0a50, CAPS, &[how_much(), Input(hex("00 a4 35 a0 0f 01 01 00"))]);
        let wired = &read(&device)[0];
        assert_eq!((&wired.id, wired.level, wired.power, wired.wired), (&reading.id, Some(53), Power::Charging, true));
    }

    #[test]
    fn asks_nothing_when_no_keyboard_is_there() {
        for paired in ["00 b2 00", "00 b2 01 34 34 50 0a 00", "00 b2 01 34 34 33 d0 01", "00 b2 01 6d 04 50 0a 01"] {
            let reading = &read(&fake::device(KEYCHRON, 0xd030, CAPS, &[who(), Input(hex(paired))]))[0];
            assert_eq!((reading.level, reading.certain), (None, false), "{paired}");
        }
    }

    #[test]
    fn the_firmware_of_the_shop_is_left_alone() {
        let mut device = fake::device(KEYCHRON, 0x0a80, CAPS, &[how_much(), Input(hex("00 ff a4"))]);
        device.place = 1;
        assert_eq!(read(&device)[0].level, None);
        assert_eq!(read(&device)[0].level, None);
        let steps = [who(), Input(hex("00 b2 01 34 34 60 08 01")), how_much(), Silence, how_much(), Silence];
        let device = fake::device(KEYCHRON, 0xd031, CAPS, &steps);
        assert_eq!(read(&device)[0].level, None);
        assert_eq!(device.fake.unwrap().left(), 0);
    }

    #[test]
    fn asks_only_receivers_and_keyboards_that_may_know() {
        for (vendor, product) in
            RECEIVERS.iter().chain(&[(KEYCHRON, 0x0a50), (KEYCHRON, 0x0a85), (KEYCHRON, 0x0e21), (KEYCHRON, 0x0ea0)])
        {
            assert!(supports(&fake::device(*vendor, *product, CAPS, &[])));
        }
        // A wired keyboard, receivers that are mostly for mice, other collections.
        for (vendor, product) in [(KEYCHRON, 0x0100), (KEYCHRON, 0xd028), (KEYCHRON, 0xd026), (0x320f, 0x504a), (0x320f, 0x5088)]
        {
            assert!(!supports(&fake::device(vendor, product, CAPS, &[])), "{product:04x}");
        }
        assert!(!supports(&fake::device(
            KEYCHRON,
            0xd030,
            Caps { page: 0x8c, usage: 1, input: 0, output: 0, feature: 1001 },
            &[]
        )));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..fake::device(KEYCHRON, 0x0a50, CAPS, &[]) }));
    }
}
