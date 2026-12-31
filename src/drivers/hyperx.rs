//! HyperX, today from HP (vendor 03F0) and before from Kingston (0951).
//!
//! HyperX buys the electronics of its headsets and mice from several makers, so there are nine
//! ways to ask, and one receiver for several devices. Most of them work the same: a short question in the right collection, and an
//! answer that repeats the question. What is special:
//!
//! - The Cloud Stinger Core and the Cloud Flight only know their voltage.
//! - The Cloud Stinger Core answers in a feature report that keeps its old content until the
//!   new one is ready.
//! - The first Cloud II takes one question each time it is opened.
//! - The Cloud Stinger 2 loses its headset when it is asked often.
//! - Question 01 of the `06 FF BB` family looks harmless, but it switches the microphone back
//!   on in some models. It is never sent.
//!
//! What every byte means comes from these projects, compared with each other and with what
//! their users reported:
//! <https://github.com/LennardKittner/HyperHeadset>,
//! <https://github.com/davidsantanaalves/HyperBatteryMonitor>,
//! <https://github.com/Sapd/HeadsetControl>,
//! <https://github.com/auto94/HyperX-Cloud-2-Battery-Monitor>,
//! <https://github.com/krisgfx9/Wireless-Device-Battery-Monitor>,
//! <https://github.com/HeyOkay/HaloBattery>,
//! <https://github.com/PMarinov1994/ngenuity-linux-cli>,
//! <https://github.com/OpenMouse-Project/mouse-protocol> and
//! <https://github.com/santeri3700/hyperx_pulsefire_dart_reverse_engineering>.

use super::{Driver, id_of};
use crate::hid::{self, Access, Bus, Caps, HidDevice, Port};
use crate::model::{Kind, Power, Reading, Trust};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "hyperx", supports: |d| product(d).is_some(), read };

const HP: u16 = 0x03f0;
const KINGSTON: u16 = 0x0951;

/// Products that are asked in the same way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Family {
    /// Report 66.
    Cloud3,
    /// Report 0C. The Cloud III S also tells whether it is charging. Nobody has seen the others do it.
    Cloud3S,
    Stinger3,
    /// Report 06 FF BB.
    Cloud2,
    Stinger2,
    /// The long question of the first receivers.
    FirstCloud2,
    FlightS,
    Alpha,
    Flight,
    StingerCore,
    /// The protocol of the newest NGENUITY, in the collection with this page. It has a question
    /// for the receiver, "is the device there?", that is useless on a cable: it always says no.
    New {
        page: u16,
        ask_link: bool,
    },
    /// The first wireless Pulsefire mice.
    FirstMice,
    /// A receiver for up to three devices, inside the OMEN computers of HP. The same protocol.
    Shared,
}

use Family::*;

const NEW: Family = New { page: 0xff00, ask_link: true };
const NEW_CABLE: Family = New { page: 0xff00, ask_link: false };

struct Product {
    vendor: u16,
    product: u16,
    /// Number of its receiver. The cable of a device has another one.
    receiver: u16,
    name: &'static str,
    family: Family,
    /// Somebody has read exactly this product.
    proven: bool,
}

const fn hp(product: u16, name: &'static str, family: Family) -> Product {
    Product { vendor: HP, product, receiver: product, name, family, proven: true }
}

const fn kingston(product: u16, name: &'static str, family: Family) -> Product {
    Product { vendor: KINGSTON, ..hp(product, name, family) }
}

impl Product {
    const fn cable_of(self, receiver: u16) -> Self {
        Product { receiver, ..self }
    }

    const fn unproven(self) -> Self {
        Product { proven: false, ..self }
    }
}

const PRODUCTS: &[Product] = &[
    hp(0x05b7, "HyperX Cloud III Wireless", Cloud3),
    hp(0x0c9d, "HyperX Cloud III Wireless", Cloud3),
    hp(0x0fcc, "HyperX Cloud III Wireless", Cloud3),
    hp(0x0995, "HyperX Cloud II Core Wireless", Cloud3),
    // Appears next to the receiver while the headset charges, and gives the same level.
    hp(0x0795, "HyperX Cloud II Core Wireless", Cloud3).cable_of(0x0995),
    hp(0x069f, "HyperX Cloud II Core Wireless", Cloud3).unproven(),
    hp(0x02cc, "HyperX Cloud III S Wireless", Cloud3S),
    hp(0x06be, "HyperX Cloud III S Wireless", Cloud3S),
    hp(0x03c6, "HyperX Cloud Stinger 3 Wireless", Stinger3),
    hp(0x01c6, "HyperX Cloud Stinger 3 Wireless", Stinger3).unproven(),
    hp(0x0dc5, "HyperX Cloud Stinger 3 Wireless", Stinger3).unproven(),
    hp(0x0fae, "HyperX Cloud MIX 2", Stinger3),
    hp(0x0696, "HyperX Cloud II Wireless", Cloud2),
    hp(0x018b, "HyperX Cloud II Wireless", Cloud2),
    hp(0x0d93, "HyperX Cloud Stinger 2 Wireless", Stinger2),
    kingston(0x1718, "HyperX Cloud II Wireless", FirstCloud2),
    kingston(0x16ea, "HyperX Cloud Flight S", FlightS),
    kingston(0x16eb, "HyperX Cloud Flight S", FlightS),
    hp(0x098d, "HyperX Cloud Alpha Wireless", Alpha),
    kingston(0x1743, "HyperX Cloud Alpha Wireless", Alpha).unproven(),
    kingston(0x1765, "HyperX Cloud Alpha Wireless", Alpha).unproven(),
    kingston(0x16c4, "HyperX Cloud Flight", Flight),
    kingston(0x1723, "HyperX Cloud Flight", Flight),
    kingston(0x1749, "HyperX Cloud Flight", Flight),
    hp(0x0e90, "HyperX Cloud Flight", Flight),
    kingston(0x170b, "HyperX Cloud Stinger Core Wireless", StingerCore),
    kingston(0x1713, "HyperX Cloud Stinger Core Wireless", StingerCore),
    hp(0x0a93, "HyperX Cloud Stinger Core Wireless", StingerCore),
    hp(0x0b93, "HyperX Cloud Stinger Core Wireless", StingerCore).unproven(),
    hp(0x0a8e, "HyperX Cloud Stinger Core Wireless DTS", StingerCore),
    kingston(0x176d, "HyperX Cloud Stinger Core Wireless DTS", StingerCore).unproven(),
    kingston(0x173f, "HyperX Cloud Core Wireless", StingerCore),
    kingston(0x1740, "HyperX Cloud Core Wireless", StingerCore).cable_of(0x173f).unproven(),
    hp(0x08be, "HyperX Cloud Alpha 2 Wireless", New { page: 0xff13, ask_link: true }),
    // Two projects disagree about what the receiver means by "there".
    hp(0x0ac1, "HyperX Cloud Flight 2", New { page: 0xff90, ask_link: false }).unproven(),
    hp(0x0cc1, "HyperX Cloud Flight 2", New { page: 0xff90, ask_link: false }).unproven(),
    hp(0x0f98, "HyperX Pulsefire Haste 2 Wireless", NEW),
    hp(0x0d97, "HyperX Pulsefire Haste 2 Wireless", NEW_CABLE).cable_of(0x0f98),
    hp(0x0299, "HyperX Pulsefire Haste 2 Wireless", NEW).unproven(),
    hp(0x0f97, "HyperX Pulsefire Haste 2 Wireless", NEW_CABLE).cable_of(0x0299).unproven(),
    hp(0x0ab5, "HyperX Pulsefire Haste 2 Core Wireless", NEW),
    hp(0x0da0, "HyperX Pulsefire Haste 2 Mini", New { page: 0, ask_link: true }), // there are two versions
    hp(0x0ba0, "HyperX Pulsefire Haste 2 Mini", New { page: 0, ask_link: false }).cable_of(0x0da0).unproven(),
    hp(0x0bb8, "HyperX Pulsefire Haste 2 S", New { page: 0xff90, ask_link: true }),
    hp(0x0ab8, "HyperX Pulsefire Haste 2 S", New { page: 0xff90, ask_link: false }).cable_of(0x0bb8),
    hp(0x06bf, "HyperX Pulsefire Saga Pro", NEW),
    hp(0x04bf, "HyperX Pulsefire Saga Pro", New { page: 0xff13, ask_link: false }).cable_of(0x06bf),
    hp(0x0fbd, "HyperX Pulsefire Fuse Wireless", New { page: 0xff90, ask_link: true }).unproven(),
    // Looks like the Saga Pro, but somebody got no answer from it with Linux.
    hp(0x0cbd, "HyperX Pulsefire Haste 2 Pro", NEW).unproven(),
    hp(0x0abd, "HyperX Pulsefire Haste 2 Pro", New { page: 0xff13, ask_link: false }).cable_of(0x0cbd).unproven(),
    hp(0x028e, "HyperX Pulsefire Haste Wireless", FirstMice),
    hp(0x048e, "HyperX Pulsefire Haste Wireless", FirstMice).cable_of(0x028e),
    kingston(0x16e1, "HyperX Pulsefire Dart", FirstMice),
    kingston(0x16e2, "HyperX Pulsefire Dart", FirstMice).cable_of(0x16e1),
    hp(0x068e, "HyperX Pulsefire Dart", FirstMice).unproven(),
    hp(0x088e, "HyperX Pulsefire Dart", FirstMice).cable_of(0x068e).unproven(),
    hp(0x01bf, "HyperX Instant Pair", Shared),
    hp(0x01c5, "HyperX Instant Pair", Shared).unproven(),
];

/// What can be linked to a shared receiver, and whether somebody has read it there.
const GUESTS: &[(u16, &str, bool)] = &[(0x05be, "HyperX Cloud III S Wireless", true), (0x0bc1, "HyperX Cloud Flight 2", false)];

impl Family {
    /// The collection that takes the question. The others of the same receiver refuse it.
    fn channel(self, c: &Caps) -> bool {
        let at = |page, usage, input, output| c.page == page && c.usage == usage && c.input >= input && c.output >= output;
        match self {
            Cloud3 | FirstCloud2 | FlightS => at(0xff13, 0x0001, 62, 62),
            Cloud3S | Stinger3 => at(0x01c0, 0x0001, 64, 64),
            Cloud2 | Stinger2 => at(0xff90, 0x0303, 20, 20),
            Alpha => at(0xff43, 0x0202, 31, 31),
            Flight => at(0xff90, 0x0303, 20, 20) || at(0xff53, 0x0303, 20, 20),
            StingerCore => c.page == 0xff00 && c.usage == 0x0001 && c.feature >= 32,
            New { page, .. } => {
                // Some have another one in FF13, two bytes longer or shorter, that is for something else.
                let known = matches!((c.page, c.usage), (0xff00, 0x0001) | (0xff90, 0xff00) | (0xff13, _));
                known && (page == c.page || page == 0 && c.page != 0xff13) && c.input == 64 && c.output == 64
            }
            FirstMice => at(0xff00, 0x0001, 65, 65) || at(0xff13, 0x0001, 65, 65),
            Shared => at(0xff90, 0xff00, 64, 64),
        }
    }
}

fn product(device: &HidDevice) -> Option<&'static Product> {
    let known = PRODUCTS.iter().find(|p| device.is(p.vendor, p.product))?;
    (device.bus == Bus::Usb && device.has(|c| known.family.channel(&c.caps))).then_some(known)
}

struct Battery {
    level: u8,
    power: Power,
    trust: Trust,
}

fn exact(level: u8, power: Power) -> Option<Battery> {
    (level <= 100).then_some(Battery { level, power, trust: Trust::Exact })
}

/// How almost all of them say what the battery is doing.
fn power(state: Option<u8>) -> Power {
    match state {
        Some(1) => Power::Charging,
        Some(2) => Power::Full,
        _ => Power::OnBattery,
    }
}

const fn ms(time: u64) -> Duration {
    Duration::from_millis(time)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(p) = product(device) else { return Vec::new() };
    if p.family == Shared {
        return shared(device, p.proven);
    }
    let kind = if p.name.contains("Pulsefire") { Kind::Mouse } else { Kind::Headset };
    let mut reading = Reading::new(id_of(p.vendor, p.receiver), p.name, kind).wired(p.receiver != p.product);
    if !p.proven {
        reading = reading.unsure();
    }
    if p.family == Stinger2 {
        return vec![in_peace(device, reading, Instant::now())];
    }
    vec![with(reading, ask(device, p.family))]
}

fn with(reading: Reading, battery: Option<Battery>) -> Reading {
    match battery {
        Some(b) => reading.level(b.level).power(b.power).trust(b.trust),
        None => reading,
    }
}

fn ask(device: &HidDevice, family: Family) -> Option<Battery> {
    let access = if family == StingerCore { Access::Features } else { Access::Talk };
    let open = || device.open(access, |c| family.channel(&c.caps));
    if family == FirstCloud2 {
        let ask = |what, at, wait| {
            let mut port = open()?;
            port.get_input(0x06); // without this the question is ignored
            long_question(&mut *port, what, at, wait)
        };
        let level = ask(0x02, 7, ms(600)).filter(|l| *l > 0)?;
        return exact(level, power(ask(0x03, 4, ms(300))));
    }
    let port = &mut *open()?;
    match family {
        Cloud3 => cloud_3(port),
        Cloud3S => cloud_3_s(port, true),
        Stinger3 => cloud_3_s(port, false),
        Cloud2 | Stinger2 => cloud_2(port),
        FirstCloud2 | FlightS => {
            let level = long_question(port, 0x02, 7, ms(600)).filter(|l| *l > 0)?;
            exact(level, power(long_question(port, 0x03, 4, ms(300))))
        }
        Alpha => alpha(port),
        Flight => flight(port),
        StingerCore => stinger_core(port),
        New { ask_link, .. } => new(port, ask_link),
        FirstMice => first_mice(port),
        Shared => None, // has its own way in `read`
    }
}

/// While the headset is off its receiver answers with zeros. It can also do that right before
/// the real answer, so zeros are not the end of the wait.
fn cloud_3(port: &mut dyn Port) -> Option<Battery> {
    let mut ask = |what: u8, wait, accept: fn(&[u8]) -> Option<u8>| {
        let question = [0x66, what];
        port.flush();
        // Somebody had a receiver that did not take it in the usual way.
        if port.write(&question) || port.set_output(&question) { hid::wait_for(port, wait, &mut |r| accept(r)) } else { None }
    };
    let level = ask(0x89, ms(600), |r| match *r {
        [0x66, 0x89 | 0x0d, high, low, level, ..] if (high, low) != (0, 0) && level <= 100 => Some(level),
        _ => None,
    })?;
    let state = ask(0x8a, ms(300), |r| match *r {
        [0x66, 0x8a | 0x0c, state, ..] => Some(state),
        _ => None,
    });
    exact(level, power(state))
}

fn cloud_3_s(port: &mut dyn Port, knows_power: bool) -> Option<Battery> {
    // The 01 in the middle means "read".
    let question = |what| [0x0c, 0x02, 0x03, 0x01, 0x00, what];
    let level = hid::ask(port, &question(0x06), ms(600), |r| match *r {
        // FF is a headset that is off, and only zeros is the question itself.
        [0x0c, 0x02, 0x03, _, _, 0x06, level, high, low, ..] if level <= 100 && (level, high, low) != (0, 0, 0) => Some(level),
        _ => None,
    })?;
    let state = |r: &[u8]| match *r {
        [0x0c, 0x02, 0x03, _, _, 0x48, state, ..] => Some(state),
        _ => None,
    };
    exact(level, power(if knows_power { hid::ask(port, &question(0x48), ms(300), state) } else { None }))
}

fn cloud_2(port: &mut dyn Port) -> Option<Battery> {
    let level = hid::ask(port, &[0x06, 0xff, 0xbb, 0x02], ms(600), |r| match *r {
        [0x06, 0xff, 0xbb, 0x02, _, high, low, level, ..] if level <= 100 && (high, low, level) != (0, 0, 0) => Some(level),
        _ => None,
    })?;
    let state = hid::ask(port, &[0x06, 0xff, 0xbb, 0x03], ms(300), |r| match *r {
        [0x06, 0xff, 0xbb, 0x03, state, ..] => Some(state),
        _ => None,
    });
    exact(level, power(state))
}

/// Only the last byte of this question changes. `at` is where the answer has the value.
fn long_question(port: &mut dyn Port, what: u8, at: usize, wait: Duration) -> Option<u8> {
    let question = [0x06, 0x00, 0x02, 0x00, 0x9a, 0x00, 0x00, 0x68, 0x4a, 0x8e, 0x0a, 0x00, 0x00, 0x00, 0xbb, what];
    hid::ask(port, &question, wait, |r| match *r {
        [0x0b, _, 0xbb, w, ..] if w == what => r.get(at).copied(),
        _ => None,
    })
}

fn alpha(port: &mut dyn Port) -> Option<Battery> {
    let mut ask = |what, wait| {
        hid::ask(port, &[0x21, 0xbb, what], ms(wait), |r| match *r {
            [0x21, 0xbb, w, value, ..] if w == what => Some(value),
            _ => None,
        })
    };
    if ask(0x03, 500)? == 1 {
        return None; // the receiver says that the headset is off
    }
    let level = ask(0x0b, 400).filter(|l| *l > 0)?;
    exact(level, power(ask(0x0c, 300)))
}

/// Lowest voltage of every step of the Cloud Flight, in millivolts.
const FLIGHT: &[(u16, u8)] = &[
    (3_970, 100),
    (3_960, 95),
    (3_940, 90),
    (3_910, 85),
    (3_890, 80),
    (3_860, 75),
    (3_840, 70),
    (3_824, 65),
    (3_804, 60),
    (3_794, 55),
    (3_784, 50),
    (3_774, 45),
    (3_764, 40),
    (3_754, 35),
    (3_744, 30),
    (3_733, 25),
    (3_704, 20),
    (3_674, 15),
    (3_584, 10),
    (3_328, 5),
    (3_000, 1),
];

fn flight(port: &mut dyn Port) -> Option<Battery> {
    let millivolts = hid::ask(port, &[0x21, 0xff, 0x05], ms(700), |r| match *r {
        [0x21, 0xff, 0x05, high, low, ..] if (high, low) != (0, 0) => Some(u16::from_be_bytes([high, low])),
        _ => None,
    })?;
    if millivolts >= 0x1014 {
        return None; // on the charger, which hides the voltage of the battery
    }
    let (_, level) = FLIGHT.iter().find(|(from, _)| millivolts >= *from)?;
    Some(Battery { level: *level, power: Power::OnBattery, trust: Trust::Voltage })
}

/// Millivolts at 100 %, 90 %, 80 % and so on down to 0 %.
type Tens = [u16; 11];

const CORE: Tens = [4_121, 4_042, 3_954, 3_905, 3_838, 3_785, 3_763, 3_738, 3_700, 3_651, 3_517];
const CORE_CHARGING: Tens = [4_130, 4_090, 4_050, 4_000, 3_967, 3_946, 3_930, 3_916, 3_871, 3_831, 3_400];

fn from_tens(tens: &Tens, millivolts: u16) -> u8 {
    for (step, pair) in tens.windows(2).enumerate() {
        if let [high, low] = *pair
            && millivolts >= low
        {
            let part = f32::from(millivolts - low) / f32::from(high - low);
            return (90.0 - 10.0 * step as f32 + 10.0 * part.min(1.0)).round() as u8;
        }
    }
    0
}

fn stinger_core(port: &mut dyn Port) -> Option<Battery> {
    if !port.set_feature(&[0xff, 0x07, 0x00, 0xfd, 0x04, 0x0c, 0xf1, 0x02, 0x01, 0x04, 0xf0, 0x0c]) {
        return None;
    }
    // Until the answer is ready the report starts in another way and has old bytes in it.
    let (state, millivolts) = (0..12).find_map(|_| {
        port.pause(ms(20));
        match port.get_feature(0xff)?[..] {
            [0xff, 0x12, 0x05, _, _, _, _, _, _, state, _, low, high, ..] => Some((state, u16::from_le_bytes([low, high]))),
            _ => None,
        }
    })?;
    if !(2_800..=4_500).contains(&millivolts) {
        return None;
    }
    let (level, power) = match state {
        0x03 => (from_tens(&CORE, millivolts), Power::OnBattery),
        0x05 => (from_tens(&CORE_CHARGING, millivolts).min(99), Power::Charging),
        0x06 => return exact(100, Power::Full),
        _ => return None,
    };
    Some(Battery { level, power, trust: Trust::Voltage })
}

fn new(port: &mut dyn Port, ask_link: bool) -> Option<Battery> {
    let link = |r: &[u8]| match *r {
        [0x53, 0x01, there, ..] => Some(there),
        _ => None,
    };
    // The receiver answers this one by itself, so a mouse that sleeps is not disturbed.
    if ask_link && hid::ask(port, &[0x52, 0x01], ms(250), link) == Some(0) {
        return None;
    }
    // While a mouse wakes up the first questions get no answer.
    let (level, state) = (0..3).find_map(|_| {
        hid::ask(port, &[0x50, 0x02], ms(250), |r| match *r {
            [0x51, 0x02, level, state, ..] => Some((level, state)),
            _ => None,
        })
    })?;
    if level == 0 { None } else { exact(level, power(Some(state))) }
}

/// The receiver keeps a list with eight bytes for each of its three places: the second is 1 while
/// the device is there, and after it come its vendor and its product. The level is asked with the
/// place in the two highest bits. The list comes back where the question went and the level in
/// another collection, so this listens to both.
fn shared(device: &HidDevice, proven: bool) -> Vec<Reading> {
    let open = |page| device.open(Access::Talk, |c| (c.caps.page, c.caps.usage) == (page, 0xff00));
    let (Some(mut front), Some(mut back)) = (open(0xff90), open(0xffa0)) else { return Vec::new() };
    let mut ask = |what: u8, how: u8| {
        front.flush();
        back.flush();
        front.write(&[what, how]).then_some(())?;
        (0..10).find_map(|_| {
            let report = front.read(ms(20)).into_iter().chain(back.read(ms(20)));
            report.into_iter().find(|r| r.starts_with(&[what + 1, how]))
        })
    };
    // 70 04 and 70 07 would change what is linked. They are never sent.
    let list = ask(0x70, 0x02).unwrap_or_default();
    let places = list.get(3..).unwrap_or_default().chunks(8).zip(1..=3);
    places
        .filter_map(|(place, number): (_, u8)| {
            let [_, there, v0, v1, p0, p1, ..] = *place else { return None };
            let product = u16::from_le_bytes([p0, p1]);
            let (_, name, known) = GUESTS.iter().find(|(p, ..)| *p == product && u16::from_le_bytes([v0, v1]) == HP)?;
            let mut reading = Reading::new(id_of(HP, product), *name, Kind::Headset);
            if !(proven && *known) {
                reading = reading.unsure();
            }
            let answer = if there == 1 { ask(0x50, 0x02 | number << 6) } else { None };
            Some(with(
                reading,
                answer.and_then(|r| match r[..] {
                    [_, _, level @ 1..=100, state, ..] => exact(level, power(Some(state))),
                    _ => None,
                }),
            ))
        })
        .collect()
}

fn first_mice(port: &mut dyn Port) -> Option<Battery> {
    // 03 is the Dart and 09 the Haste. With 02 before them it is an error, not a level.
    let answer = |r: &[u8]| match *r {
        [_, 0x51, 0x00, 0x00, 0x03 | 0x09, level @ 1..=100, state, ..] => Some((level, state)),
        _ => None,
    };
    let (level, state) = (0..2).find_map(|_| hid::ask(port, &[0x00, 0x51], ms(400), answer))?;
    exact(level, power(Some(state)))
}

/// What is known of a receiver that must be left in peace, and until when.
struct Resting {
    place: u32,
    until: Instant,
    last: Reading,
}

static RESTING: Mutex<Vec<Resting>> = Mutex::new(Vec::new());

/// People saw the Cloud Stinger 2 lose its headset, sometimes until the receiver was plugged in
/// again, when it was asked at every occasion or while the two were still finding each other.
/// So it is left alone at first and then asked once a minute, or less if it does not answer.
fn in_peace(device: &HidDevice, reading: Reading, now: Instant) -> Reading {
    let mut resting = RESTING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(known) = resting.iter_mut().find(|r| r.place == device.place) else {
        resting.push(Resting { place: device.place, until: now + ms(15_000), last: reading.clone() });
        return reading;
    };
    if now >= known.until {
        known.last = with(reading, ask(device, Stinger2));
        known.until = now + if known.last.level.is_some() { ms(60_000) } else { ms(180_000) };
    }
    known.last.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{fake, fake::Step, fake::Step::*};

    fn caps(page: u16, usage: u16, input: u16, output: u16, feature: u16) -> Caps {
        Caps { page, usage, input, output, feature }
    }

    /// Reads a device that has its channel and also a collection that must not be used.
    fn talk(vendor: u16, product: u16, channel: Caps, steps: &[Step]) -> Reading {
        let device = fake::device_with(vendor, product, &[caps(0x000c, 1, 62, 62, 0), channel], steps);
        assert!((DRIVER.supports)(&device), "{product:04x} is not supported");
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.as_ref().unwrap().left(), 0, "the conversation was not finished");
        reading
    }

    fn shown(reading: &Reading) -> (Option<u8>, Power) {
        (reading.level, reading.power)
    }

    const CLOUD_3: Caps = Caps { page: 0xff13, usage: 1, input: 62, output: 62, feature: 0 };
    const CLOUD_3_S: Caps = Caps { page: 0x01c0, usage: 1, input: 64, output: 64, feature: 0 };
    const CLOUD_2: Caps = Caps { page: 0xff90, usage: 0x0303, input: 20, output: 20, feature: 0 };

    /// Capture of NGENUITY with a Cloud II Core: 48 %. The zeros in front were seen in a Cloud III.
    #[test]
    fn cloud_3_waits_for_the_real_answer() {
        let reading = talk(
            HP,
            0x0995,
            CLOUD_3,
            &[
                Write(vec![0x66, 0x89]),
                Input(vec![0x66, 0x89, 0x00, 0x00, 0x00]),
                Input(vec![0x66, 0x82, 0x01, 0x00, 0x64]), // the answer to another program
                Input(vec![0x66, 0x89, 0x0e, 0xd7, 0x30]),
                Write(vec![0x66, 0x8a]),
                Input(vec![0x66, 0x8a, 0x00, 0x00]),
            ][..],
        );
        assert_eq!(shown(&reading), (Some(48), Power::OnBattery));
        assert_eq!(
            (reading.id.as_str(), reading.trust, reading.certain, reading.wired),
            ("03f0:0995", Trust::Exact, true, false)
        );
    }

    #[test]
    fn cloud_2_core_has_a_second_number_while_it_charges() {
        let reading = talk(
            HP,
            0x0795,
            CLOUD_3,
            &[
                Write(vec![0x66, 0x89]),
                Input(vec![0x66, 0x0d, 0x0f, 0xd7, 0x32]), // the same answer with its other number
                Write(vec![0x66, 0x8a]),
                Input(vec![0x66, 0x0c, 0x01]),
            ],
        );
        assert_eq!(shown(&reading), (Some(50), Power::Charging));
        assert_eq!((reading.id.as_str(), reading.wired), ("03f0:0995", true));
    }

    #[test]
    fn a_headset_that_is_off_gets_one_question() {
        let off = [Write(vec![0x66, 0x89]), Input(vec![0x66, 0x89, 0, 0, 0]), Silence];
        assert_eq!(talk(HP, 0x0fcc, CLOUD_3, &off).level, None);
        let off = [Write(vec![0x0c, 2, 3, 1, 0, 6]), Input(vec![0x0c, 2, 3, 1, 0, 6, 0xff]), Silence];
        assert_eq!(talk(HP, 0x02cc, CLOUD_3_S, &off).level, None);
        let off = [Write(vec![0x06, 0xff, 0xbb, 2]), Input(vec![0x06, 0xff, 0xbb, 2]), Silence];
        assert_eq!(talk(HP, 0x0696, CLOUD_2, &off).level, None);
    }

    /// Captures of a Cloud III S (39 %) and of the question coming back before the answer.
    #[test]
    fn cloud_3_s_and_its_echo() {
        let reading = talk(
            HP,
            0x06be,
            CLOUD_3_S,
            &[
                Write(vec![0x0c, 0x02, 0x03, 0x01, 0x00, 0x06]),
                Input(vec![0x0c, 0x02, 0x03, 0x01, 0x00, 0x06]),
                Input(vec![0x0d, 0x02, 0x03, 0x00, 0x03, 0x01]), // somebody muted the microphone
                Input(vec![0x0c, 0x02, 0x03, 0x01, 0x00, 0x06, 0x27, 0x0e, 0xb8]),
                Write(vec![0x0c, 0x02, 0x03, 0x01, 0x00, 0x48]),
                Input(vec![0x0c, 0x02, 0x03, 0x01, 0x00, 0x48, 0x02]),
            ],
        );
        assert_eq!(shown(&reading), (Some(39), Power::Full));
    }

    /// The other headsets with this protocol are not asked if they are charging.
    #[test]
    fn stinger_3_and_mix_2() {
        for product in [0x03c6, 0x01c6, 0x0dc5, 0x0fae] {
            let steps = [Write(vec![0x0c, 2, 3, 1, 0, 6]), Input(vec![0x0c, 0x02, 0x03, 0x01, 0x00, 0x06, 0x47, 0x0f, 0x40])];
            assert_eq!(shown(&talk(HP, product, CLOUD_3_S, &steps)), (Some(71), Power::OnBattery));
        }
    }

    #[test]
    fn cloud_2_while_it_charges() {
        let reading = talk(
            HP,
            0x018b,
            CLOUD_2,
            &[
                Write(vec![0x06, 0xff, 0xbb, 0x02]),
                Input(vec![0x06, 0xff, 0xbb, 0x03, 0x01, 0x00, 0x00, 0x63]),
                Input(vec![0x06, 0xff, 0xbb, 0x02, 0x00, 0x0f, 0x12, 0x3e]), // capture: 62 %
                Write(vec![0x06, 0xff, 0xbb, 0x03]),
                Input(vec![0x06, 0xff, 0xbb, 0x03, 0x01]),
            ],
        );
        assert_eq!(shown(&reading), (Some(62), Power::Charging));
    }

    #[test]
    fn stinger_2_is_left_in_peace() {
        let answer = |level| {
            vec![
                Write(vec![0x06, 0xff, 0xbb, 0x02]),
                Input(vec![0x06, 0xff, 0xbb, 0x02, 0x00, 0x0f, 0x12, level]),
                Write(vec![0x06, 0xff, 0xbb, 0x03]),
                Input(vec![0x06, 0xff, 0xbb, 0x03, 0x00]),
            ]
        };
        let steps = [answer(62), answer(61), vec![Write(vec![0x06, 0xff, 0xbb, 0x02]), Silence], answer(60)].concat();
        let mut device = fake::device(HP, 0x0d93, CLOUD_2, &steps);
        device.place = 0x51e2;
        let start = Instant::now();
        let left = |device: &HidDevice| device.fake.as_ref().unwrap().left();
        let at = |second: u64| {
            let empty = Reading::new("x".into(), "x", Kind::Headset);
            let reading = in_peace(&device, empty, start + Duration::from_secs(second));
            (reading.level, left(&device))
        };
        assert_eq!(at(0), (None, 14)); // it may still be looking for its headset
        assert_eq!(at(14), (None, 14));
        assert_eq!(at(16), (Some(62), 10));
        assert_eq!(at(36), (Some(62), 10)); // the panel is open: same answer, no question
        assert_eq!(at(77), (Some(61), 6));
        assert_eq!(at(140), (None, 4)); // switched off
        assert_eq!(at(210), (None, 4));
        assert_eq!(at(321), (Some(60), 0));
        // Another receiver has its own rest.
        let mut other = fake::device(HP, 0x0d93, CLOUD_2, &answer(50));
        other.place = 0x51e3;
        assert!((DRIVER.supports)(&other));
        assert_eq!((read(&other)[0].level, left(&other)), (None, 4));
    }

    const LONG: [u8; 15] = [0x06, 0x00, 0x02, 0x00, 0x9a, 0x00, 0x00, 0x68, 0x4a, 0x8e, 0x0a, 0x00, 0x00, 0x00, 0xbb];

    fn long(what: u8) -> Step {
        Write([&LONG[..], &[what]].concat())
    }

    #[test]
    fn the_first_cloud_2_is_opened_for_each_question() {
        let old = Input(vec![0x06, 0x00, 0x02]);
        let reading = talk(
            KINGSTON,
            0x1718,
            CLOUD_3,
            &[
                old.clone(),
                long(0x02),
                Input(vec![0x0b, 0x00, 0xbb, 0x02, 0x00, 0x00, 0x00, 0x4b]),
                old,
                long(0x03),
                Input(vec![0x0b, 0x00, 0xbb, 0x03, 0x02]),
            ],
        );
        assert_eq!(shown(&reading), (Some(75), Power::Full));
    }

    #[test]
    fn flight_s() {
        let steps = [
            long(0x02),
            Input(vec![0x0b, 0x00, 0xbb, 0x03, 0x01, 0x00, 0x00, 0x64]), // another program asked for the charger
            Input(vec![0x0b, 0x00, 0xbb, 0x02, 0x00, 0x00, 0x00, 0x37]),
            long(0x03),
            Silence,
        ];
        assert_eq!(shown(&talk(KINGSTON, 0x16ea, CLOUD_3, &steps)), (Some(55), Power::OnBattery));
        // Its other collection with the same lengths is for the volume keys.
        assert!(!(DRIVER.supports)(&fake::device(KINGSTON, 0x16ea, caps(0x000c, 1, 62, 62, 0), &[])));
    }

    /// Capture of a Cloud Alpha Wireless at 85 %, 4094 mV.
    #[test]
    fn alpha_on_and_off() {
        let channel = caps(0xff43, 0x0202, 31, 31, 0);
        let reading = talk(
            HP,
            0x098d,
            channel,
            &[
                Write(vec![0x21, 0xbb, 0x03]),
                Input(vec![0x21, 0xbb, 0x03, 0x02]),
                Write(vec![0x21, 0xbb, 0x0b]),
                Input(vec![0x21, 0xbb, 0x25, 0x54]), // sent on its own
                Input(vec![0x21, 0xbb, 0x0b, 0x55, 0x0f, 0xfe, 0x01]),
                Write(vec![0x21, 0xbb, 0x0c]),
                Input(vec![0x21, 0xbb, 0x0c, 0x00]),
            ],
        );
        assert_eq!(shown(&reading), (Some(85), Power::OnBattery));
        let off = [Write(vec![0x21, 0xbb, 0x03]), Input(vec![0x21, 0xbb, 0x03, 0x01])];
        assert_eq!(talk(HP, 0x098d, channel, &off).level, None);
    }

    #[test]
    fn flight_only_knows_its_voltage() {
        let at = |millivolts: u16| {
            let [high, low] = millivolts.to_be_bytes();
            let steps = [Write(vec![0x21, 0xff, 0x05]), Input(vec![0x64, 0x01]), Input(vec![0x21, 0xff, 0x05, high, low])];
            talk(KINGSTON, 0x1723, CLOUD_2, &steps)
        };
        assert_eq!(at(3_790).trust, Trust::Voltage);
        for (millivolts, level) in
            [(3_000, 1), (3_583, 5), (3_584, 10), (3_732, 20), (3_733, 25), (3_839, 65), (3_840, 70), (3_970, 100), (4_115, 100)]
        {
            assert_eq!(shown(&at(millivolts)), (Some(level), Power::OnBattery), "{millivolts} mV");
        }
        assert_eq!(at(4_116).level, None); // charging
        assert_eq!(at(2_999).level, None);
        let off = [Write(vec![0x21, 0xff, 0x05]), Input(vec![0x21, 0xff, 0x05, 0, 0]), Silence];
        assert_eq!(talk(HP, 0x0e90, caps(0xff53, 0x0303, 20, 20, 0), &off).level, None);
    }

    /// Captures of a Cloud Stinger Core: 3.602 V and 4.085 V, and 4.102 V while charging.
    #[test]
    fn stinger_core_waits_until_the_report_is_new() {
        let question = SetFeature(vec![0xff, 0x07, 0x00, 0xfd, 0x04, 0x0c, 0xf1, 0x02, 0x01, 0x04, 0xf0, 0x0c]);
        let old = Feature(vec![0xff, 0x01, 0x00, 0xfe, 0x0c, 0x04, 0x1f, 0x0b, 0x01, 0x03, 0x05, 0x01, 0x0e]);
        let at = |state: u8, low: u8, high: u8| {
            let new =
                Feature(vec![0xff, 0x12, 0x05, 0xfe, 0x0c, 0x04, 0x1f, 0x0b, 0x01, state, 0x05, low, high, 0, 0, 3, 0x68, 0x10]);
            talk(KINGSTON, 0x170b, caps(0xff00, 1, 64, 64, 64), &[question.clone(), old.clone(), Silence, new])
        };
        assert_eq!((at(0x03, 0x12, 0x0e).trust, shown(&at(0x03, 0x12, 0x0e))), (Trust::Voltage, (Some(6), Power::OnBattery)));
        assert_eq!(shown(&at(0x03, 0xf5, 0x0f)), (Some(95), Power::OnBattery));
        assert_eq!(shown(&at(0x05, 0x06, 0x10)), (Some(93), Power::Charging));
        assert_eq!((at(0x06, 0x30, 0x10).trust, shown(&at(0x06, 0x30, 0x10))), (Trust::Exact, (Some(100), Power::Full)));
        assert_eq!(at(0x01, 0x12, 0x0e).level, None);
        let off = [vec![question], vec![old; 12]].concat();
        assert_eq!(talk(HP, 0x0a93, caps(0xff00, 1, 64, 64, 64), &off).level, None);
    }

    #[test]
    fn voltage_curves_stay_in_range() {
        for tens in [&CORE, &CORE_CHARGING] {
            assert_eq!((from_tens(tens, 0), from_tens(tens, 5_000)), (0, 100));
            assert_eq!(
                (0..11).map(|i| from_tens(tens, tens[i])).collect::<Vec<_>>(),
                (0..11).map(|i| 100 - 10 * i).collect::<Vec<_>>()
            );
        }
    }

    const MOUSE: Caps = Caps { page: 0xff00, usage: 1, input: 64, output: 64, feature: 64 };

    /// Capture of a Haste 2 Wireless (54 %), with the reports that fill the channel after it wakes up.
    #[test]
    fn haste_2_may_need_the_question_again() {
        let reading = talk(
            HP,
            0x0f98,
            MOUSE,
            &[
                Write(vec![0x52, 0x01]),
                Input(vec![0x45, 0x02]),
                Input(vec![0x53, 0x01, 0x01]),
                Write(vec![0x50, 0x02]),
                Input(vec![0xff, 0x01]),
                Silence,
                Write(vec![0x50, 0x02]),
                Input(vec![0xfb, 0x13, 0x00, 0x28]),
                Input(vec![0x51, 0x02, 0x36, 0x00, 0x1a, 0x00, 0x00, 0x0f]),
            ],
        );
        assert_eq!(shown(&reading), (Some(54), Power::OnBattery));
        assert_eq!((reading.kind, reading.id.as_str()), (Kind::Mouse, "03f0:0f98"));
    }

    #[test]
    fn a_mouse_that_sleeps_is_not_woken_up() {
        let steps = [Write(vec![0x52, 0x01]), Input(vec![0x53, 0x01, 0x00])];
        assert_eq!(talk(HP, 0x0ab5, MOUSE, &steps).level, None);
        // An answer of zero is not a level either.
        let steps = [Write(vec![0x52, 1]), Input(vec![0x53, 1, 1]), Write(vec![0x50, 2]), Input(vec![0x51, 2, 0, 0xff])];
        assert_eq!(talk(HP, 0x06bf, MOUSE, &steps).level, None);
    }

    /// Capture of a Haste 2 on its cable: 91 %, charging.
    #[test]
    fn a_mouse_on_its_cable_is_the_same_mouse() {
        let steps = [Write(vec![0x50, 0x02]), Input(vec![0x51, 0x02, 0x5b, 0x01, 0x1c, 0x00, 0xea, 0x10])];
        let reading = talk(HP, 0x0d97, MOUSE, &steps);
        assert_eq!(shown(&reading), (Some(91), Power::Charging));
        assert_eq!((reading.id.as_str(), reading.wired), ("03f0:0f98", true));
    }

    /// Capture of a Cloud Alpha 2: 93 %.
    #[test]
    fn alpha_2_and_flight_2() {
        let answer = Input(vec![0x51, 0x02, 0x5d, 0x00, 0x19, 0x00, 0x61, 0x10]);
        let steps = [Write(vec![0x52, 0x01]), Input(vec![0x53, 0x01, 0x01]), Write(vec![0x50, 0x02]), answer.clone()];
        let reading = talk(HP, 0x08be, caps(0xff13, 0xff00, 64, 64, 64), &steps);
        assert_eq!((reading.kind, shown(&reading)), (Kind::Headset, (Some(93), Power::OnBattery)));
        let reading = talk(HP, 0x0ac1, caps(0xff90, 0xff00, 64, 64, 64), &[Write(vec![0x50, 0x02]), answer]);
        assert_eq!((reading.level, reading.certain), (Some(93), false));
    }

    /// Captures of a Dart (57 %, charging) and of the first Haste Wireless (73 %).
    #[test]
    fn the_first_mice() {
        let channel = caps(0xff00, 1, 65, 65, 65);
        let dart = |answer: Vec<u8>| talk(KINGSTON, 0x16e1, channel, &[Write(vec![0x00, 0x51]), Input(answer)]);
        let reading = dart(vec![0, 0x51, 0x00, 0x00, 0x03, 0x39, 0x01, 0x0f, 0x84, 0x0f, 0x02, 0x40]);
        assert_eq!((shown(&reading), reading.certain), ((Some(57), Power::Charging), true));
        let steps = [Write(vec![0x00, 0x51]), Input(vec![0, 0x51, 0x00, 0x00, 0x09, 0x49, 0x00, 0x0a, 0x1d])];
        assert_eq!(shown(&talk(HP, 0x028e, channel, &steps)), (Some(73), Power::OnBattery));
        // Its error has a 5 where the level would be.
        let error = Input(vec![0, 0x51, 0x00, 0x02, 0xec, 0x05]);
        let steps = [Write(vec![0x00, 0x51]), error.clone(), Silence, Write(vec![0x00, 0x51]), error, Silence];
        assert_eq!(talk(KINGSTON, 0x16e1, channel, &steps).level, None);
    }

    /// The owner of a Cloud III S told what came back from the receiver in his computer: place 1,
    /// 62 %, and in which collection. The rest of the list is made up.
    #[test]
    fn a_receiver_for_several_devices() {
        let front = caps(0xff90, 0xff00, 64, 64, 64);
        let back = caps(0xffa0, 0xff00, 64, 64, 64);
        let talk = |steps: &[Step]| {
            let device = fake::device_with(HP, 0x01bf, &[caps(0x000c, 1, 3, 0, 0), front, back], steps);
            assert!((DRIVER.supports)(&device));
            let found = read(&device);
            assert_eq!(device.fake.as_ref().unwrap().left(), 0, "the conversation was not finished");
            found
        };
        let list = |first: u8, second: u8| {
            let mut list = vec![0x71, 0x02, 0x02];
            list.extend([0x00, first, 0xf0, 0x03, 0xbe, 0x05, 0x00, 0x00]);
            list.extend([0x00, second, 0xf0, 0x03, 0xc1, 0x0b, 0x00, 0x00]);
            Input(list)
        };
        let news = Input(vec![0xfb, 0x0d, 0x01]);
        let found = talk(&[
            Write(vec![0x70, 0x02]),
            news.clone(),
            list(1, 0),
            Write(vec![0x50, 0x42]),
            Input(vec![0x51, 0x82, 0x20, 0x00]), // of another place
            news,
            Input(vec![0x51, 0x42, 0x3e, 0x00]),
        ]);
        let [first, second] = &found[..] else { panic!("{found:?}") };
        assert_eq!((first.id.as_str(), shown(first), first.certain), ("03f0:05be", (Some(62), Power::OnBattery), true));
        assert_eq!((second.id.as_str(), second.level, second.certain), ("03f0:0bc1", None, false));
        let found = talk(&[Write(vec![0x70, 0x02]), list(0, 1), Write(vec![0x50, 0x82]), Input(vec![0x51, 0x82, 0x20, 0x01])]);
        assert_eq!(found.iter().map(shown).collect::<Vec<_>>(), [(None, Power::OnBattery), (Some(32), Power::Charging)]);
        assert!(talk(&[Write(vec![0x70, 0x02]), Silence]).is_empty());
        assert!(talk(&[Write(vec![0x70, 0x02]), Input(vec![0x71, 0x02, 0x00, 0x00, 0x01])]).is_empty());
        // Without the collection for the answers nothing is asked.
        let device = fake::device_with(HP, 0x01bf, &[front], &[]);
        assert!(read(&device).is_empty());
    }

    /// Answers always the same, whatever it is asked.
    struct Parrot {
        words: Vec<u8>,
        left: u8,
    }

    impl Parrot {
        fn hear(&mut self) -> bool {
            self.left = 2;
            true
        }

        fn say(&mut self) -> Option<Vec<u8>> {
            self.left = self.left.checked_sub(1)?;
            Some(self.words.clone())
        }
    }

    impl Port for Parrot {
        fn caps(&self) -> Caps {
            Caps::default()
        }
        fn write(&mut self, _: &[u8]) -> bool {
            self.hear()
        }
        fn set_output(&mut self, _: &[u8]) -> bool {
            self.hear()
        }
        fn read(&mut self, _: Duration) -> Option<Vec<u8>> {
            self.say()
        }
        fn get_input(&mut self, _: u8) -> Option<Vec<u8>> {
            self.say()
        }
        fn set_feature(&mut self, _: &[u8]) -> bool {
            self.hear()
        }
        fn get_feature(&mut self, _: u8) -> Option<Vec<u8>> {
            Some(self.words.clone())
        }
        fn flush(&mut self) {}
        fn pause(&mut self, _: Duration) {}
    }

    /// Reports that are too short, or full of the largest number, must not close the program.
    #[test]
    fn strange_answers_do_no_harm() {
        type Way = (fn(&mut dyn Port) -> Option<Battery>, &'static [u8]);
        let ways: [Way; 10] = [
            (cloud_3, &[0x66, 0x89, 0x0e, 0xd7, 0x30]),
            (|p| cloud_3_s(p, true), &[0x0c, 0x02, 0x03, 0x01, 0x00, 0x06, 0x27, 0x0e, 0xb8]),
            (cloud_2, &[0x06, 0xff, 0xbb, 0x02, 0x00, 0x0f, 0x12, 0x3e]),
            (|p| exact(long_question(p, 2, 7, ms(1))?, Power::Full), &[0x0b, 0x00, 0xbb, 0x02, 0x00, 0x00, 0x00, 0x4b]),
            (alpha, &[0x21, 0xbb, 0x0b, 0x55, 0x0f, 0xfe, 0x01]),
            (flight, &[0x21, 0xff, 0x05, 0x0f, 0x00]),
            (stinger_core, &[0xff, 0x12, 0x05, 0xfe, 0x0c, 0x04, 0x1f, 0x0b, 0x01, 0x03, 0x05, 0x12, 0x0e]),
            (|p| new(p, true), &[0x51, 0x02, 0x36, 0x00, 0x1a]),
            (|p| new(p, false), &[0x51, 0x02, 0x36, 0x00, 0x1a]),
            (first_mice, &[0x00, 0x51, 0x00, 0x00, 0x03, 0x39, 0x01]),
        ];
        for (ask, whole) in ways {
            for length in 0..=whole.len() {
                for filler in [0x00, 0x7f, 0xff] {
                    let mut words = whole[..length].to_vec();
                    ask(&mut Parrot { words: words.clone(), left: 2 });
                    words.resize(whole.len(), filler);
                    assert!(ask(&mut Parrot { words, left: 2 }).is_none_or(|b| b.level <= 100));
                }
            }
        }
    }

    /// What Windows shows for real receivers, as their owners sent it to the projects above. The
    /// collection that takes the question goes first.
    const SEEN: &[(u16, u16, &str)] = &[
        (HP, 0x05b7, "FF13:0001 62/62/0, 000C:0001 2/0/0, 000B:0005 2/2/0"),
        (HP, 0x0fcc, "FF13:0001 62/62/0, 000C:0001 2/0/0, 000B:0005 2/2/0"),
        (HP, 0x02cc, "01C0:0001 64/64/0, 000B:0005 2/2/0, FFC0:0202 32/32/0, 170F:0202 8/8/0, FF13:0001 62/62/0"),
        (
            HP,
            0x03c6,
            "01C0:0001 64/64/0, FFC0:0202 32/32/0, 170F:0202 8/8/0, 000C:0001 2/0/0, FF13:0001 62/62/0, 000B:0005 2/2/0",
        ),
        (
            HP,
            0x01c6,
            "01C0:0001 64/64/0, 000C:0001 2/0/0, FF13:0001 62/62/0, 000B:0005 2/2/0, FFC0:0202 32/32/0, 170F:0202 8/8/0",
        ),
        (HP, 0x0696, "FF90:0303 20/20/0, FF00:0001 64/64/64"),
        (HP, 0x018b, "FF90:0303 20/20/0, 000C:0001 5/0/0, FFC0:0001 2/0/0, FF00:0001 64/64/64"),
        (HP, 0x0d93, "FF90:0303 20/20/0, 000C:0001 5/0/0, FFC0:0001 2/0/0, FF00:0001 64/64/64"),
        (KINGSTON, 0x1718, "FF13:0001 62/62/0, 000C:0001 62/62/0, 000C:0001 2/0/0"),
        (KINGSTON, 0x16ea, "FF13:0001 62/62/0, 000C:0001 62/62/0, 000C:0001 2/0/0"),
        (HP, 0x098d, "FF43:0202 31/31/0, 000C:0001 2/0/0"),
        (KINGSTON, 0x16c4, "FF53:0303 20/20/0, 000C:0001 5/0/0, FFC0:0001 2/0/0, FF00:0001 64/64/64"),
        (KINGSTON, 0x1723, "FF90:0303 20/20/0, 000C:0001 5/0/0, FFC0:0001 2/0/0, FF00:0001 64/64/64"),
        (KINGSTON, 0x173f, "FF00:0001 64/64/64, 000C:0001 5/0/0, FFC0:0001 2/0/0"),
        (KINGSTON, 0x176d, "FF00:0001 64/64/64, 000C:0001 5/0/0, FFC0:0001 2/0/0"),
        (HP, 0x08be, "FF13:FF00 64/64/64, FF13:0001 65/65/65, 0001:0006 9/2/0, 0001:0006 16/0/0, 000C:0001 3/0/0"),
        (HP, 0x0ac1, "FF90:FF00 64/64/0, FF13:0001 62/62/0, 000C:0001 2/0/0, 000B:0005 2/2/0"),
        (HP, 0x0ab5, "FF00:0001 64/64/64, 0001:0006 9/2/0, 0001:0002 12/0/0, 000C:0001 3/0/0"),
        (HP, 0x0f98, "FF00:0001 64/64/64, 0001:0006 9/2/0, 0001:0002 12/0/0, 0059:0001 0/0/51, 000C:0001 3/0/0"),
        (HP, 0x0cbd, "FF00:0001 64/64/64, FF13:0001 62/62/0, 0001:0006 7/2/0, 000C:0001 6/0/0, 0059:0001 0/0/51"),
        (HP, 0x0abd, "FF13:0001 64/64/64, 0001:0002 11/0/65, 0001:0006 9/2/0, 000C:0001 3/0/0, 0059:0001 0/0/51"),
        (HP, 0x0da0, "FF90:FF00 64/64/64, 0001:0080 2/0/0, 0001:0002 12/0/0, 000C:0001 3/0/0, FFFF:0001 0/0/65"),
        (HP, 0x0bb8, "FF90:FF00 64/64/64, 000C:0001 3/0/0, FFFF:0001 0/0/65, 0001:0006 16/0/0, 0059:0001 0/0/51"),
        (HP, 0x06bf, "FF00:0001 64/64/64, 000C:0001 6/0/0, 0059:0001 0/0/51, FF13:0001 62/62/0, 0001:0006 7/2/0"),
        (HP, 0x0fbd, "FF90:FF00 64/64/64, FF00:0001 0/0/64, 0001:0002 13/0/0, 0001:0006 16/0/0, 000C:0001 3/0/0"),
        (HP, 0x028e, "FF00:0001 65/65/0, 0001:0006 9/2/0, 0001:0002 7/0/0, 000C:0001 3/0/0"),
        (HP, 0x048e, "FF00:0001 65/65/0, 0001:0002 12/0/0, 0001:0006 9/0/0, 000C:0001 3/0/0"),
        (KINGSTON, 0x16e1, "FF00:0001 65/65/65, 0001:0006 9/0/0, 000C:0001 3/0/0, 0001:0002 7/0/0"),
    ];

    fn collections(text: &str) -> Vec<Caps> {
        let one = |part: &str| {
            let (place, lengths) = part.split_once(' ').unwrap();
            let (page, usage) = place.split_once(':').unwrap();
            let n: Vec<u16> = lengths.split('/').map(|n| n.parse().unwrap()).collect();
            caps(u16::from_str_radix(page, 16).unwrap(), u16::from_str_radix(usage, 16).unwrap(), n[0], n[1], n[2])
        };
        text.split(", ").map(one).collect()
    }

    #[test]
    fn real_receivers_have_one_channel() {
        for (vendor, product, text) in SEEN {
            let all = collections(text);
            let device = fake::device_with(*vendor, *product, &all, &[]);
            let known = super::product(&device).unwrap_or_else(|| panic!("{product:04x} is not supported"));
            let taken: Vec<_> = all.iter().filter(|c| known.family.channel(c)).collect();
            assert_eq!(taken, [&all[0]], "{product:04x}");
        }
    }

    #[test]
    fn the_table_is_sound() {
        for (i, p) in PRODUCTS.iter().enumerate() {
            let twin = PRODUCTS[..i].iter().any(|q| (q.vendor, q.product) == (p.vendor, p.product));
            assert!(!twin, "{:04x}:{:04x} is there twice", p.vendor, p.product);
            assert!(p.name.starts_with("HyperX "));
            // A cable belongs to a receiver of the table with the same name.
            assert!(
                PRODUCTS.iter().any(|q| (q.vendor, q.product, q.name) == (p.vendor, p.receiver, p.name)),
                "{:04x}",
                p.product
            );
        }
    }

    #[test]
    fn only_wireless_products_through_the_right_channel() {
        let everything: Vec<Caps> = [
            (0xff13, 1, 62, 62, 0),
            (0x01c0, 1, 64, 64, 0),
            (0xff90, 0x0303, 20, 20, 0),
            (0xff43, 0x0202, 31, 31, 0),
            (0xff53, 0x0303, 20, 20, 0),
            (0xff00, 1, 64, 64, 64),
            (0xff00, 1, 65, 65, 65),
            (0xff90, 0xff00, 64, 64, 64),
            (0xff13, 0xff00, 64, 64, 64),
        ]
        .map(|(page, usage, input, output, feature)| caps(page, usage, input, output, feature))
        .to_vec();
        for p in PRODUCTS {
            assert!((DRIVER.supports)(&fake::device_with(p.vendor, p.product, &everything, &[])), "{:04x}", p.product);
            assert!(!(DRIVER.supports)(&fake::device(p.vendor, p.product, caps(0x000c, 1, 64, 64, 64), &[])));
            let mut bluetooth = fake::device_with(p.vendor, p.product, &everything, &[]);
            bluetooth.bus = Bus::Bluetooth;
            assert!(!(DRIVER.supports)(&bluetooth));
        }
        // Headsets and mice with a cable, and a receiver that does not answer.
        for (vendor, product) in [
            (HP, 0x089d),
            (HP, 0x03cc),
            (HP, 0x0f8f),
            (HP, 0x038f),
            (HP, 0x0cc2),
            (KINGSTON, 0x16ed),
            (KINGSTON, 0x1727),
            (HP, 0x0c8c),
        ] {
            assert!(!(DRIVER.supports)(&fake::device_with(vendor, product, &everything, &[])), "{product:04x}");
        }
    }
}
