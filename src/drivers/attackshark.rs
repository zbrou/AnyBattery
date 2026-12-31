//! Attack Shark mice, and the ones of Inphic, Delux, FURYCUBE, IO, ARDOR and MAMBASNAKE with the
//! same receiver (Beken electronics, vendor 1D57).
//!
//! Nothing has to be asked. The mouse says its level every two seconds while it is being used:
//!
//! ```text
//! 03 MM 40 ST LL    MM model   ST 1 on battery, 2 charged, 3 charging   LL level
//! ```
//!
//! The level stops moving while it charges. When a mouse connects, it first says 100 % and then the
//! real level, so 100 is only believed when it is said twice. A few models count tens instead, and
//! the ARDOR Fury V2 only knows quarters.
//!
//! Sources: [BatteryTray](https://github.com/qu1ncky/BatteryTray) (`xenta.rs`),
//! [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) (`misc_mice.cpp`, issues
//! 31 and 3004), its [version in Rust](https://github.com/ferloom/Wireless-Device-Battery-Monitor)
//! (`attackshark.rs`) and
//! [attackshark-battery-windows](https://github.com/daeoxide/attackshark-battery-windows).

use super::Driver;
use super::mice;
use crate::hid::{Bus, Collection, HidDevice};
use crate::model::{Kind, Power, Reading, Trust};
use std::time::Duration;

pub const DRIVER: Driver =
    Driver { name: "attackshark", supports: |d| d.vendor == VENDOR && d.bus == Bus::Usb && d.has(news_channel), read };

const VENDOR: u16 = 0x1d57;
const RECEIVER: u16 = 0xfa60;
const RECEIVER_8K: u16 = 0xfa65;

/// Mice on their own cable, with the receiver they come with.
#[rustfmt::skip]
const CABLES: &[(u16, u16)] = &[
    (0xfa55, RECEIVER), (0x2155, RECEIVER), (0x212c, RECEIVER), (0x2015, RECEIVER), (0xfa71, RECEIVER),
    (0xfa41, RECEIVER), (0x211b, RECEIVER), (0xfa50, RECEIVER), (0xfa56, RECEIVER), (0x2126, RECEIVER_8K),
];

#[rustfmt::skip]
const MODELS: &[(u8, &str)] = &[
    (0x01, "Attack Shark X3 Pro"), (0x02, "Attack Shark X8 SE"),   (0x05, "FURYCUBE F1 Pro / F3"), (0x06, "Attack Shark X8 Plus"),
    (0x07, "Attack Shark X11 SE"), (0x08, "Attack Shark X8 Pro"),  (0x0e, "Attack Shark G3 Pro"),  (0x20, "Delux M600 Pro"),
    (0x30, "Delux M900 Pro"),      (0x3d, "Delux M900 Pro"),       (0x41, "Inphic IN6"),           (0x42, "Inphic IN9"),
    (0x47, "IO Nova SE"),          (0x4d, "Attack Shark X3"),      (0x4e, "Attack Shark X3 Max"),  (0x50, "Delux M900 Pro"),
    (0x55, "Attack Shark X11"),    (0x66, "FURYCUBE G3"),          (0x73, "Inphic IN10R MAX"),     (0x74, "Inphic IN10 MAX"),
    (0x77, "FURYCUBE G11"),        (0x90, "Inphic IN9 Ultra"),     (0x92, "Inphic IN6 SE"),        (0x93, "Inphic IN10"),
    (0x95, "Inphic IN9 Pro"),      (0x99, "Inphic INX"),           (0x9f, "FURYCUBE G13S"),        (0xb1, "Attack Shark X1"),
    (0xbc, "MAMBASNAKE M3"),       (0xbe, "Attack Shark X11 Pro"), (0xc2, "FURYCUBE F1"),          (0xc3, "FURYCUBE G9"),
    (0xc9, "FURYCUBE G9 PRO"),     (0xe5, "Attack Shark V3 Pro"),  (0xea, "Attack Shark V3"),
    // They count tens, or nobody has seen them with less than 100 %.
    (0x10, "Attack Shark wireless mouse"), (0x24, "Attack Shark V6"), (0x85, "Attack Shark X6"), (0xb3, "Press Play Atlas"),
    (ARDOR, "ARDOR GAMING Fury V2"),
];

const ARDOR: u8 = 0x00;
/// X6, R1 and some X3, and the Atlas.
const TENS: &[u8] = &[0x10, 0xb3];
const UNPROVEN: &[u8] = &[0x24, 0x85];

/// Most receivers use a page that is almost nobody else's. One version of the 8K receiver does not.
fn news_channel(c: &Collection) -> bool {
    c.caps.input == 5 && c.caps.output == 0 && matches!((c.caps.page, c.caps.usage), (0x000a, _) | (0xff00, 0x0001))
}

/// What a mouse says of itself: model, state and level.
type News = (u8, u8, u8);

fn news(report: &[u8]) -> Option<News> {
    match report {
        [0x03, model, 0x40 | 0x41 | 0x43, state, level, ..] => Some((*model, *state, *level)),
        _ => None,
    }
}

/// The first thing that every mouse says when it connects, true or not.
fn is_greeting((_, state, level): News) -> bool {
    (state, level) == (1, 100)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let cable = CABLES.iter().find(|(cable, _)| *cable == device.product);
    let own = cable.map_or(device.product, |(_, receiver)| *receiver);
    // They tell their name by this same way, so the last one is kept for when they are asleep.
    let heard = device.overheard(news_channel, Duration::from_millis(2_500), |r| news(r).is_some_and(|n| !is_greeting(n)));
    let all: Vec<News> = heard.iter().filter_map(|r| news(r)).collect();
    let last = all.last().copied();
    let reading = Reading::new(super::id_of(VENDOR, own), mice::called(device, ""), Kind::Mouse).wired(cable.is_some());
    let name = MODELS.iter().find(|(code, _)| last.is_some_and(|(model, ..)| *code == model)).map(|(_, name)| name.to_string());
    let said = name.map(|name| Reading { name, ..reading.clone() });
    let reading = mice::remembered(reading, said);
    let sure = cable.is_some() || matches!(device.product, RECEIVER | RECEIVER_8K | 0xfa61 | 0xfa62);
    let reading = if sure { reading } else { reading.unsure() };
    let Some(last) = last.filter(|last| !is_greeting(*last) || all.len() > 1 && all[all.len() - 2] == *last) else {
        return vec![reading];
    };
    match meaning(last) {
        Some((level, power, trust)) => vec![reading.level(level).power(power).trust(trust)],
        None => vec![reading],
    }
}

fn meaning((model, state, level): News) -> Option<(u8, Power, Trust)> {
    if model == ARDOR && state >= 0x10 {
        let level = match state >> 4 {
            0x1 => 25,
            0x3 => 50,
            0x7 => 75,
            0xf => 100,
            _ => return None,
        };
        return Some((level, Power::OnBattery, Trust::Steps));
    }
    if TENS.contains(&model) {
        // Here the state is the sensitivity that was chosen.
        return (1..=10).contains(&level).then(|| (level * 10, Power::OnBattery, Trust::Steps));
    }
    // A small number from a mouse nobody has compared with its program could be tens.
    let proven = MODELS.iter().any(|(code, _)| *code == model) && !UNPROVEN.contains(&model) && model != ARDOR;
    let lowest = if proven { 1 } else { 11 };
    match state {
        2 => Some((100, Power::Full, Trust::Exact)),
        1 | 3 if (lowest..=100).contains(&level) => Some((level, mice::power(state == 3, level), Trust::Exact)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{Caps, fake, fake::Step::*};

    const NEWS: Caps = Caps { page: 0x000a, usage: 0x0000, input: 5, output: 0, feature: 0 };

    fn said(product: u16, frames: &[&str]) -> Reading {
        let steps: Vec<_> = frames.iter().map(|f| Input(hex(f))).collect();
        let device = fake::device(VENDOR, product, NEWS, &steps);
        assert!((DRIVER.supports)(&device));
        read(&device).remove(0)
    }

    /// Reports of real mice: Attack Shark X11, Delux M900 Pro, G3 Pro on battery and on its cable.
    #[test]
    fn reads_real_mice() {
        let x11 = said(RECEIVER, &["03 55 40 01 63", "03 55 01 00 00", "03 55 40 01 63"]);
        assert_eq!((x11.level, x11.power, x11.name.as_str()), (Some(99), Power::OnBattery, "Attack Shark X11"));
        let delux = said(RECEIVER_8K, &["03 50 41 01 45"]);
        assert_eq!((delux.level, delux.name.as_str(), delux.id.as_str()), (Some(69), "Delux M900 Pro", "1d57:fa65"));
        let cable = said(0x212c, &["03 0e 40 03 47"]);
        assert_eq!((cable.level, cable.power, cable.wired, cable.id.as_str()), (Some(71), Power::Charging, true, "1d57:fa60"));
        assert_eq!(said(RECEIVER, &["03 07 40 02 55"]).power, Power::Full);
    }

    #[test]
    fn one_hundred_must_be_said_twice() {
        assert_eq!(said(RECEIVER, &["03 e5 40 01 64"]).level, None);
        assert_eq!(said(RECEIVER, &["03 e5 40 01 4b", "03 e5 40 01 64"]).level, None);
        assert_eq!(said(RECEIVER, &["03 e5 40 01 64", "03 e5 40 01 4b"]).level, Some(75));
        assert_eq!(said(RECEIVER, &["03 47 40 01 64", "03 47 40 01 64"]).level, Some(100));
    }

    /// The X3 of an owner whose program said 90 %, and an ARDOR Fury V2 at 50 %.
    #[test]
    fn some_count_in_another_way() {
        let x3 = said(RECEIVER, &["03 10 40 01 09"]);
        assert_eq!((x3.level, x3.trust, x3.name.as_str()), (Some(90), Trust::Steps, "Attack Shark wireless mouse"));
        assert_eq!(said(RECEIVER, &["03 10 40 03 08"]).power, Power::OnBattery);
        assert_eq!(said(RECEIVER, &["03 00 40 33 07"]).level, Some(50));
        assert_eq!(said(RECEIVER, &["03 00 40 f7 0a"]).level, Some(100));
        assert_eq!(said(RECEIVER, &["03 00 40 53 0a"]).level, None);
        // A model nobody knows: 8 could be 80.
        assert_eq!(said(RECEIVER, &["03 fe 40 01 08"]).level, None);
        assert_eq!(said(RECEIVER, &["03 fe 40 01 2a"]).level, Some(42));
    }

    #[test]
    fn silence_and_other_news_give_no_level() {
        assert_eq!(said(0xfa61, &[]).level, None);
        assert_eq!(said(0xfa61, &["03 3d 50 00 06", "03 55 40 00 32", "03 55 40 01 c8"]).level, None);
        assert!(said(0xfa61, &[]).certain && !said(0x9999, &[]).certain);
    }

    #[test]
    fn a_mouse_that_sleeps_keeps_its_name() {
        assert_eq!(said(0xfa62, &["03 e5 40 01 4b"]).name, "Attack Shark V3 Pro");
        let asleep = said(0xfa62, &[]);
        assert_eq!((asleep.level, asleep.name.as_str()), (None, "Attack Shark V3 Pro"));
        assert_eq!(said(0xfa62, &["03 4e 40 01 4b"]).name, "Attack Shark X3 Max");
    }

    #[test]
    fn only_these_mice_are_heard() {
        for (i, (code, name)) in MODELS.iter().enumerate() {
            assert!(MODELS[i + 1..].iter().all(|(other, _)| other != code), "{name} is twice");
        }
        assert!(CABLES.iter().all(|(cable, _)| ![RECEIVER, RECEIVER_8K].contains(cable)));
        let supports = |vendor, caps| (DRIVER.supports)(&fake::device(vendor, RECEIVER, caps, &[]));
        assert!(supports(VENDOR, Caps { page: 0xff00, usage: 1, ..NEWS }));
        assert!(!supports(VENDOR, Caps { input: 8, ..NEWS }) && !supports(0x1d58, NEWS));
    }
}
