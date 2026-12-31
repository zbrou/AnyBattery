//! Mice with a receiver of Rongyuan (or ROYUAN): AJAZZ AJ159 and AJ179 PRO, Attack Shark R3 and X3 PRO, EWEADN
//! GS01 and others.
//!
//! The receiver itself remembers the level of one mouse and one keyboard. Command F7 of its feature
//! report gives both, without talking to them:
//!
//! ```text
//! 00 F7  ->  00 .. KK MM KO MO .. TT     KK, MM levels of keyboard and mouse
//!                                        KO, MO zero when it is there   TT 1 keyboard, 2 mouse
//! ```
//!
//! Nobody says if it is charging. Most receivers of this factory come with a keyboard. Only the ones
//! that were seen with a mouse are here.
//!
//! Sources: [BatteryTray](https://github.com/qu1ncky/BatteryTray) (`rongyuan.rs`, checked with an
//! Attack Shark R3), [HaloBattery](https://github.com/HeyOkay/HaloBattery) (`docs/protocols.md`,
//! issues 289 and 615) and
//! [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor) (`rongyuan.rs`).

use super::mice;
use super::{Driver, id, slot_id};
use crate::hid::{self, Access, Bus, Caps, Collection, HidDevice, Port};
use crate::model::{Kind, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver {
    name: "royuan_mouse",
    supports: |d| d.vendor == 0x3151 && d.bus == Bus::Usb && RECEIVERS.contains(&d.product) && d.has(control),
    read,
};

const RECEIVERS: &[u16] = &[0x402d, 0x5007, 0x5031, 0x5045];

fn control(c: &Collection) -> bool {
    c.caps == Caps { page: 0xffff, usage: 0x0002, input: 0, output: 0, feature: 65 }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let name = mice::called(device, "");
    let mouse = Reading::new(id(device), &name, Kind::Mouse);
    // It is only shown after it has been there once.
    let keyboard = Reading::new(slot_id(device, "keyboard"), name.replace("mouse", "keyboard"), Kind::Keyboard).unsure();
    let status = device.open(Access::Features, control).and_then(|mut port| status(&mut *port).or_else(|| status(&mut *port)));
    let [keys, moves] = status.unwrap_or_default();
    let with = |reading: Reading, level: Option<u8>| match level {
        Some(level) => reading.level(level),
        None => reading,
    };
    vec![with(mouse, moves), with(keyboard, keys)]
}

/// Levels of the keyboard and of the mouse, when they are there.
fn status(port: &mut dyn Port) -> Option<[Option<u8>; 2]> {
    hid::ask_by_feature(port, &[0x00, 0xf7], Duration::from_millis(30), 4, |r| match r {
        // Empty until the receiver has something to say.
        [_, _, 0, 0, 0, 0, 0, ..] => None,
        [_, _, keyboard, mouse, no_keyboard, no_mouse, _, kinds, ..] => {
            let level = |level: u8, away: u8, kind: u8| {
                (away == 0 && (1..=100).contains(&level) && (*kinds == 0 || kinds & kind != 0)).then_some(level)
            };
            Some([level(*keyboard, *no_keyboard, 1), level(*mouse, *no_mouse, 2)])
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};

    const CONTROL: Caps = Caps { page: 0xffff, usage: 0x0002, input: 0, output: 0, feature: 65 };

    fn levels(answers: &[&str]) -> [Option<u8>; 2] {
        let mut steps = vec![SetFeature(hex("00 f7"))];
        steps.extend(answers.iter().map(|a| Feature(hex(a))));
        let device = HidDevice { label: "AJAZZ 2.4G 8K".into(), ..fake::device(0x3151, 0x402d, CONTROL, &steps) };
        assert!((DRIVER.supports)(&device));
        let [mouse, keyboard] = read(&device).try_into().unwrap();
        assert_eq!((mouse.name.as_str(), keyboard.name.as_str()), ("AJAZZ wireless mouse", "AJAZZ wireless keyboard"));
        assert!(mouse.certain && !keyboard.certain);
        assert_eq!(device.fake.unwrap().left(), 0);
        [mouse.level, keyboard.level]
    }

    /// Attack Shark R3 at 75 %, AJAZZ AJ159 APEX at 84 % and a receiver with both.
    #[test]
    fn a_receiver_knows_the_mouse_and_the_keyboard() {
        assert_eq!(levels(&["00 01 00 4b 01 00 01 00"]), [Some(75), None]);
        assert_eq!(levels(&["00", "00 01 00 54 01 00 01 02"]), [Some(84), None]);
        assert_eq!(levels(&["00 01 50 2a 00 00 01 03"]), [Some(42), Some(80)]);
    }

    #[test]
    fn what_is_not_there_has_no_level() {
        assert_eq!(levels(&["00 01 00 32 01 01 01 00"]), [None, None]); // asleep
        assert_eq!(levels(&["00 01 4d 00 00 00 01 01"]), [None, Some(77)]); // it never had a mouse
        assert_eq!(levels(&["00 01 00 00 01 00 01 02"]), [None, None]); // it has just connected
        let ask = SetFeature(hex("00 f7"));
        let empty = [ask.clone(), Silence, Silence, Silence, Silence, ask, Silence, Silence, Silence, Silence];
        assert!(read(&fake::device(0x3151, 0x5031, CONTROL, &empty)).iter().all(|r| r.level.is_none()));
    }

    #[test]
    fn only_these_receivers_are_asked() {
        let supports = |vendor, product, caps| (DRIVER.supports)(&fake::device(vendor, product, caps, &[]));
        assert!(!supports(0x3151, 0x5030, CONTROL) && !supports(0x3151, 0x5026, CONTROL));
        assert!(!supports(0x3151, 0x402d, Caps { usage: 0, ..CONTROL }) && !supports(0x373e, 0x402d, CONTROL));
    }
}
