//! Lofree Flow Lite84 on its 2.4 GHz receiver.
//!
//! The receiver is a CompX one, as in many mice: reports 08 of 17 bytes on FF02:0002, in which all
//! the bytes add up to 55. With 80 in byte 5 the question is for a keyboard.
//!
//! - 03, is it there? The receiver knows it: [6] is 1.
//! - 04, battery: [6] level, [7] is 1 while it charges, [8] and [9] millivolts.
//!
//! The first receivers used Apple's number 05AC:024F. Many devices call themselves "2.4G Wireless
//! Receiver", so this is only shown when it has given a level.
//!
//! Sources: HeyOkay/HaloBattery (docs/protocols.md; #557, whose owner checked level and cable) and
//! DigitalEdens/lofree-mac-2-4ghz-dongle-battery.

use super::polite::{self, Answer};
use super::{Driver, id};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "lofree", supports, read };

const ONLINE: u8 = 3;
const BATTERY: u8 = 4;

fn talks(c: &Collection) -> bool {
    c.caps.page == 0xff02 && c.caps.usage == 2 && (c.caps.input, c.caps.output, c.caps.feature) == (17, 17, 0)
}

fn supports(device: &HidDevice) -> bool {
    (device.is(0x3554, 0xfa0a) || device.is(0x05ac, 0x024f))
        && device.bus == Bus::Usb
        && device.label == "2.4G Wireless Receiver"
        && device.has(talks)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let blank = Reading::new(id(device), "Lofree Flow Lite84", Kind::Keyboard).unsure();
    polite::read(device, polite::USUAL, blank.clone(), |_| {
        let Some(mut port) = device.open(Access::Talk, talks) else { return Answer::Off };
        match ask(&mut *port, ONLINE) {
            Some([1, _]) => {}
            Some(_) => return Answer::Off,
            None => return Answer::Silence,
        }
        match ask(&mut *port, BATTERY) {
            Some([level @ 1..=100, cable]) => Answer::Is(blank.level(level).charging(cable == 1)),
            _ => Answer::Mute,
        }
    })
}

/// Bytes 6 and 7 of the answer.
fn ask(port: &mut dyn Port, command: u8) -> Option<[u8; 2]> {
    let mut question = [8, command, 0, 0, 0, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    question[16] = 0x55u8.wrapping_sub(sum(&question));
    hid::ask(port, &question, Duration::from_millis(400), |answer| match answer {
        [8, c, 0, _, _, _, a, b, rest @ ..] if *c == command && rest.len() == 9 && sum(answer) == 0x55 => Some([*a, *b]),
        _ => None,
    })
}

fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, byte| sum.wrapping_add(*byte))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*, fake::hex};
    use crate::model::Power;

    const CAPS: Caps = Caps { page: 0xff02, usage: 2, input: 17, output: 17, feature: 0 };
    const IS_IT_THERE: &str = "08 03 00 00 00 80 00 00 00 00 00 00 00 00 00 00 ca";

    fn receiver(steps: &[Step]) -> HidDevice {
        let mut device = fake::device(0x3554, 0xfa0a, CAPS, steps);
        device.label = "2.4G Wireless Receiver".into();
        device
    }

    fn answer(command: u8, data: &[u8]) -> Step {
        let mut report = vec![8, command, 0, 0, 0, 0x80];
        report.extend(data);
        report.resize(16, 0);
        report.push(0x55u8.wrapping_sub(sum(&report)));
        Input(report)
    }

    #[test]
    fn reads_level_and_cable() {
        for (cable, power) in [(0, Power::OnBattery), (1, Power::Charging)] {
            let device = receiver(&[
                Write(hex(IS_IT_THERE)),
                answer(ONLINE, &[1]),
                Write(hex("08 04 00 00 00 80 00 00 00 00 00 00 00 00 00 00 c9")),
                answer(ONLINE, &[1]), // for another program
                answer(BATTERY, &[62, cable, 0x0f, 0x2c]),
            ]);
            let reading = &read(&device)[0];
            assert_eq!((reading.level, reading.power), (Some(62), power));
        }
    }

    #[test]
    fn one_that_is_off_is_not_asked_more() {
        for there in [answer(ONLINE, &[0]), Silence, Input(hex("08 03 00 00 00 80 01 00 00 00 00 00 00 00 00 00 00"))] {
            let reading = &read(&receiver(&[Write(hex(IS_IT_THERE)), there]))[0];
            assert_eq!((reading.level, reading.certain), (None, false));
        }
    }

    #[test]
    fn asks_only_this_receiver() {
        assert!(supports(&receiver(&[])));
        assert!(!supports(&HidDevice { label: "Compx Receiver".into(), ..receiver(&[]) }));
        assert!(!supports(&HidDevice { product: 0xfa09, ..receiver(&[]) }));
        assert!(!supports(&HidDevice { vendor: 0x320f, product: 0x504a, ..receiver(&[]) }));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..receiver(&[]) }));
        let mut mchose = receiver(&[]);
        (mchose.vendor, mchose.product, mchose.collections[0].caps) = (0x05ac, 0x024f, Caps { input: 20, output: 20, ..CAPS });
        assert!(!supports(&mchose));
    }
}
