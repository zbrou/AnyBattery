//! SteelSeries: Arctis headsets, the wireless mice and the wireless Apex keyboards.
//!
//! Every product has one vendor collection that takes a short question and brings the answer
//! too, but each generation has its own question and puts the level in another byte.
//! [`PRODUCTS`] says which [`Way`] each one follows. What is not there is never asked, because
//! the same bytes can mean something else: the question for the wireless Arctis Nova Pro is
//! reported to turn the wired one up to full volume.
//!
//! The receiver of a headset answers from its memory. While the headset is off it repeats the
//! last level, so what counts is the byte that says whether the headset is there.
//!
//! One question is enough for a headset, and more can do harm: some of them make the Arctis
//! Nova 5 crackle, two together drop the receiver of the Arctis 7 off USB, and the base of the
//! Arctis Pro Wireless stops answering. The radio of the mice and keyboards loses answers
//! instead, so those are asked up to three times.
//!
//! Sources. Most of them leave out the report ID when it is 0, so their offsets are one less:
//! - <https://github.com/Sapd/HeadsetControl> and
//!   <https://github.com/torvalds/linux/blob/master/drivers/hid/hid-steelseries-arctis.c>, headsets.
//! - <https://github.com/loteran/Arctis-Sound-Manager> and <https://github.com/elegos/Linux-Arctis-Manager>,
//!   what the program of SteelSeries expects from each headset.
//! - <https://github.com/flozz/rivalcfg>, mice.
//! - <https://github.com/ushineko/sanshoku> and <https://github.com/HeyOkay/HaloBattery>, keyboards.

use super::{Driver, id_of, name_or, slot_id};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading, Trust};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "steelseries", supports, read };

const VENDOR: u16 = 0x1038;

/// The question for a product and its answer, both with the report ID in front.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Way {
    /// `06 12` → `06 12 link level`. Link 1 is off.
    Arctis1,
    /// `06 18` → `06 18 level`. Level 0 is off.
    Arctis7,
    /// `00 20` → `00 AA link - voltage charging`. Link 1 is on.
    Arctis9,
    /// `00 41 AA` → `00 link 02`, where link 4 is on, and `00 40 AA` → `00 level 00`, from 0 to 4.
    ArctisPro,
    /// `00 B0` → `00 B0 link level charger`. Link 3 is on. The level goes from 0 to 4.
    Arctis7Plus,
    /// The same, and charger 0 also means that the headset is not there.
    Nova7Steps,
    /// Like the last one, with a percentage.
    Nova7,
    /// `00 B0` → `00 B0 link - level charger`. Link 3 is on.
    Nova5,
    /// `00 B0` → `00 B0 - - left right left% right%`. Earbud 3 is out of the case.
    GameBuds,
    /// `06 B0` → `06 B0 - - - - level spare`, both from 0 to 8. Byte 14 is the link and byte 15 the charger.
    NovaPro,
    /// `01 B0` → the same with percentages.
    NovaElite,
    /// `00 D2`, or `00 92` on the cable → the same byte and `level`, in steps of 5 %.
    Aerox,
    /// `00 D2`, or `00 92` on the cable → the same byte and `status level`.
    AeroxGen2,
    /// Like the Aerox. If it does not answer, it also announces its level in another collection.
    Apex2022,
    /// `00 AA 01` → `00 level` and zeros. They use AAA batteries.
    Rival3,
    /// `00 AA 01` → `00 level 00 charging`.
    Rival650,
    /// `00 92` → `00 92 00 level - spare`.
    RivalPro,
}

impl Way {
    /// The collection to talk to: page, usage and length of its reports.
    fn uses(self, collection: &Collection) -> bool {
        let (page, usage, length) = match self {
            Way::Arctis1 | Way::Arctis7 => (0xff43, 0x0202, 31),
            Way::ArctisPro => (0xff00, 1, 33),
            Way::NovaPro | Way::NovaElite => (0xffc0, 1, 64),
            _ => (0xffc0, 1, 65),
        };
        let caps = collection.caps;
        // An owner of the Arctis 9 read a longer output report in its descriptor.
        let output = if self == Way::Arctis9 && caps.output == 515 { 65 } else { caps.output };
        (caps.page, caps.usage, caps.input, output) == (page, usage, length, length)
    }
}

struct Product {
    receiver: u16,
    /// On its own cable it has another number.
    cable: Option<u16>,
    way: Way,
    kind: Kind,
    name: &'static str,
}

impl Product {
    const fn cable(self, number: u16) -> Self {
        Product { cable: Some(number), ..self }
    }
}

const fn headset(receiver: u16, way: Way, name: &'static str) -> Product {
    Product { receiver, cable: None, way, kind: Kind::Headset, name }
}

const fn mouse(receiver: u16, way: Way, name: &'static str) -> Product {
    Product { receiver, cable: None, way, kind: Kind::Mouse, name }
}

const fn keyboard(receiver: u16, way: Way, name: &'static str) -> Product {
    Product { receiver, cable: None, way, kind: Kind::Keyboard, name }
}

const PRODUCTS: &[Product] = &[
    headset(0x12b3, Way::Arctis1, "Arctis 1 Wireless"),
    headset(0x12b6, Way::Arctis1, "Arctis 1 Wireless for Xbox"),
    headset(0x12d0, Way::Arctis1, "Arctis 1 Wireless Cyberpunk 2077 Edition"),
    headset(0x12d2, Way::Arctis1, "Arctis 1 Wireless for Xbox Cyberpunk 2077 Edition"),
    headset(0x12d5, Way::Arctis1, "Arctis 7P"),
    headset(0x12d7, Way::Arctis1, "Arctis 7X"),
    headset(0x1260, Way::Arctis7, "Arctis 7"),
    headset(0x12ad, Way::Arctis7, "Arctis 7"),
    headset(0x12c2, Way::Arctis9, "Arctis 9"),
    headset(0x1290, Way::ArctisPro, "Arctis Pro Wireless"),
    headset(0x220e, Way::Arctis7Plus, "Arctis 7+"),
    headset(0x2212, Way::Arctis7Plus, "Arctis 7P+"),
    headset(0x2216, Way::Arctis7Plus, "Arctis 7X+"),
    headset(0x2236, Way::Arctis7Plus, "Arctis 7+ Destiny 2 Edition"),
    headset(0x12f2, Way::Nova7Steps, "Arctis Nova 4"),
    headset(0x12f6, Way::Nova7Steps, "Arctis Nova 4X"),
    headset(0x2202, Way::Nova7Steps, "Arctis Nova 7"),
    headset(0x2206, Way::Nova7Steps, "Arctis Nova 7X"),
    headset(0x220a, Way::Nova7Steps, "Arctis Nova 7P"),
    headset(0x223a, Way::Nova7Steps, "Arctis Nova 7 Diablo IV Edition"),
    headset(0x227a, Way::Nova7Steps, "Arctis Nova 7 World of Warcraft Edition"),
    // The sources do not agree on this one. `nova` accepts both scales.
    headset(0x2258, Way::Nova7Steps, "Arctis Nova 7X"),
    headset(0x227e, Way::Nova7, "Arctis Nova 7 Gen 2"),
    headset(0x229e, Way::Nova7, "Arctis Nova 7X Gen 2"),
    headset(0x2298, Way::Nova7, "Arctis Nova 7P Gen 2"),
    // The first generation after an update, which gives it another number.
    headset(0x22a1, Way::Nova7, "Arctis Nova 7"),
    headset(0x22a5, Way::Nova7, "Arctis Nova 7X"),
    headset(0x22ad, Way::Nova7, "Arctis Nova 7X"),
    headset(0x22a7, Way::Nova7, "Arctis Nova 7P"),
    headset(0x22a9, Way::Nova7, "Arctis Nova 7 Diablo IV Edition"),
    headset(0x22ab, Way::Nova7, "Arctis Nova 7 World of Warcraft Edition"),
    headset(0x2232, Way::Nova5, "Arctis Nova 5").cable(0x2230),
    headset(0x2253, Way::Nova5, "Arctis Nova 5X"),
    headset(0x2264, Way::Nova5, "Arctis Nova 5X"),
    headset(0x2269, Way::Nova5, "Arctis Nova 3P Wireless"),
    headset(0x226d, Way::Nova5, "Arctis Nova 3X Wireless"),
    headset(0x230a, Way::GameBuds, "Arctis GameBuds"),
    headset(0x2317, Way::GameBuds, "Arctis GameBuds X"),
    headset(0x12e0, Way::NovaPro, "Arctis Nova Pro Wireless"),
    headset(0x12e5, Way::NovaPro, "Arctis Nova Pro Wireless X"),
    headset(0x225d, Way::NovaPro, "Arctis Nova Pro Wireless X"),
    headset(0x2244, Way::NovaElite, "Arctis Nova Elite"),
    headset(0x2270, Way::NovaElite, "Arctis Nova Elite"),
    headset(0x2290, Way::NovaElite, "Arctis Nova Pro Omni"),
    mouse(0x1838, Way::Aerox, "Aerox 3 Wireless").cable(0x183a),
    mouse(0x1878, Way::Aerox, "Aerox 3 Wireless CS2 Dragon Lore Edition").cable(0x187a),
    mouse(0x1852, Way::Aerox, "Aerox 5 Wireless").cable(0x1854),
    mouse(0x185c, Way::Aerox, "Aerox 5 Wireless Destiny 2 Edition").cable(0x185e),
    mouse(0x1860, Way::Aerox, "Aerox 5 Wireless Diablo IV Edition").cable(0x1862),
    mouse(0x1858, Way::Aerox, "Aerox 9 Wireless").cable(0x185a),
    mouse(0x1874, Way::Aerox, "Aerox 9 Wireless World of Warcraft Edition").cable(0x1876),
    mouse(0x1840, Way::Aerox, "Prime Wireless").cable(0x1842),
    mouse(0x1848, Way::Aerox, "Prime Mini Wireless").cable(0x184a),
    mouse(0x1890, Way::AeroxGen2, "Aerox 3 Wireless Gen 2").cable(0x1892),
    mouse(0x1830, Way::Rival3, "Rival 3 Wireless"),
    mouse(0x1872, Way::Rival3, "Rival 3 Wireless Gen 2"),
    mouse(0x1726, Way::Rival650, "Rival 650 Wireless").cable(0x172b),
    mouse(0x1880, Way::RivalPro, "Rival Pro"),
    keyboard(0x1624, Way::Apex2022, "Apex Pro Mini Wireless").cable(0x1626),
    keyboard(0x1630, Way::Apex2022, "Apex Pro TKL Wireless").cable(0x1632),
    keyboard(0x1644, Way::Aerox, "Apex Pro TKL Wireless Gen 3").cable(0x1646),
];

fn known(device: &HidDevice) -> Option<&'static Product> {
    PRODUCTS.iter().find(|p| p.receiver == device.product || p.cable == Some(device.product))
}

fn supports(device: &HidDevice) -> bool {
    device.vendor == VENDOR && device.bus == Bus::Usb && known(device).is_some_and(|p| device.has(|c| p.way.uses(c)))
}

/// Percentage, what the charger does and how fine the scale is.
type Battery = (u8, Power, Trust);

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(product) = known(device) else { return Vec::new() };
    let name = match product.way {
        // The Sensei Pro has the same receiver, which says whose it is.
        Way::RivalPro if !device.label.trim().is_empty() => name_or(device, "SteelSeries"),
        _ => format!("SteelSeries {}", product.name),
    };
    let wired = product.cable == Some(device.product);
    let reading = Reading::new(id_of(VENDOR, product.receiver), &name, product.kind).wired(wired);
    if product.way == Way::Nova5
        && let Some(last) = rested(device)
    {
        return last;
    }
    let Some(mut port) = device.open(Access::Talk, |c| product.way.uses(c)) else { return vec![reading] };
    let (battery, spare) = ask(device, &mut *port, product.way, wired);
    let mut readings = vec![filled(reading, battery)];
    if spare.is_some() {
        let waiting = Reading::new(slot_id(device, "spare"), format!("{name} (spare battery)"), product.kind);
        readings.push(filled(waiting, spare));
    }
    if product.way == Way::Nova5 && battery.is_some() {
        let mut answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
        answers.retain(|(place, _, _)| *place != device.place);
        answers.push((device.place, Instant::now(), readings.clone()));
    }
    readings
}

/// About one question in ten makes a Nova 5 crackle, so each answer is good for a while.
const REST: Duration = Duration::from_secs(10 * 60);
static ANSWERS: Mutex<Vec<(u32, Instant, Vec<Reading>)>> = Mutex::new(Vec::new());

fn rested(device: &HidDevice) -> Option<Vec<Reading>> {
    let answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, when, readings) = answers.iter().find(|(place, _, _)| *place == device.place)?;
    (!cfg!(test) && when.elapsed() < REST).then(|| readings.clone())
}

fn filled(reading: Reading, battery: Option<Battery>) -> Reading {
    match battery {
        Some((level, power, trust)) => reading.level(level).power(power).trust(trust),
        None => reading,
    }
}

/// The battery in use, if the device is on, and the one that waits in the base station, if there is one.
fn ask(device: &HidDevice, port: &mut dyn Port, way: Way, wired: bool) -> (Option<Battery>, Option<Battery>) {
    // The receiver only passes on a question that carries this bit.
    let relayed = if wired { 0x92 } else { 0x92 | 0x40 };
    let battery = match way {
        Way::Arctis1 => question(port, &[0x06, 0x12], 1, arctis_1).flatten(),
        Way::Arctis7 => arctis_7(port),
        Way::Arctis9 => question(port, &[0, 0x20], 1, arctis_9).flatten(),
        Way::ArctisPro => arctis_pro(port),
        Way::Arctis7Plus | Way::Nova7Steps | Way::Nova7 | Way::Nova5 => question(port, &[0, 0xb0], 1, |r| nova(r, way)).flatten(),
        Way::GameBuds => question(port, &[0, 0xb0], 1, game_buds).flatten(),
        Way::NovaPro => return question(port, &[0x06, 0xb0], 1, |r| base_station(r, 0x06)).unwrap_or_default(),
        Way::NovaElite => return question(port, &[0x01, 0xb0], 1, |r| base_station(r, 0x01)).unwrap_or_default(),
        Way::Aerox | Way::AeroxGen2 => question(port, &[0, relayed], 3, |r| relay(r, relayed, way)).flatten(),
        Way::Apex2022 => question(port, &[0, relayed], 3, |r| relay(r, relayed, way)).unwrap_or_else(|| last_event(device)),
        Way::Rival3 | Way::Rival650 => question(port, &[0, 0xaa, 0x01], 2, |r| rival(r, way)),
        Way::RivalPro => return question(port, &[0, 0x92], 2, rival_pro).unwrap_or_default(),
    };
    (battery, None)
}

/// Ask up to `tries` times, in about a second. `answer` passes over what is not for this question.
fn question<T>(port: &mut dyn Port, request: &[u8], tries: u32, answer: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
    let wait = Duration::from_millis(900) / tries;
    (0..tries).find_map(|_| hid::ask(port, request, wait, &answer))
}

fn on_battery(level: u8) -> Battery {
    (level, Power::OnBattery, Trust::Exact)
}

/// For something on a charger that does not say if it has finished.
fn plugged(level: u8) -> Power {
    if level >= 100 { Power::Full } else { Power::Charging }
}

/// A scale that goes from 0 to `top`.
fn steps(level: u8, top: u8) -> (u8, Trust) {
    ((level.min(top) as u16 * 100 / top as u16) as u8, Trust::Steps)
}

/// The rest of an answer that has nothing else to be recognised by. Its end may be rubbish.
fn zeros(rest: &[u8]) -> bool {
    rest.iter().take(12).all(|byte| *byte == 0)
}

// The functions that read an answer give nothing if it is for another question. If it is for
// this one there is something, which in turn has nothing inside when the device is off.

fn arctis_1(r: &[u8]) -> Option<Option<Battery>> {
    match *r {
        [0x06, 0x12, 1, ..] => Some(None),
        [0x06, 0x12, _, level, ..] => Some(Some(on_battery(level))),
        _ => None,
    }
}

fn arctis_7(port: &mut dyn Port) -> Option<Battery> {
    let answer = |r: &[u8]| match *r {
        [0x06, 0x18, level, ..] => Some(level),
        _ => None,
    };
    let mut level = question(port, &[0x06, 0x18], 1, answer)?;
    if level == 3 {
        // It may be what is left of another program's question, "is the headset there", whose
        // answer is 3. The receiver needs 10 ms between two questions.
        port.pause(Duration::from_millis(50));
        level = question(port, &[0x06, 0x18], 1, answer)?;
    }
    (level > 0).then(|| on_battery(level))
}

fn arctis_9(r: &[u8]) -> Option<Option<Battery>> {
    match *r {
        // Hundredths of a volt, without the high byte: from 3.56 V to 4.10 V.
        [0, 0xaa, 1, _, raw, charging, ..] => {
            let level = (raw.clamp(0x64, 0x9a) - 0x64) as u16 * 100 / (0x9a - 0x64);
            let power = if charging == 1 { Power::Charging } else { Power::OnBattery };
            Some(Some((level as u8, power, Trust::Voltage)))
        }
        [0, 0xaa | 0x55, ..] => Some(None),
        _ => None,
    }
}

/// The answers do not repeat the question, but their second byte tells them apart.
fn arctis_pro(port: &mut dyn Port) -> Option<Battery> {
    let on = question(port, &[0, 0x41, 0xaa], 1, |r| match *r {
        [0, link @ (2 | 4), 2, ref rest @ ..] if zeros(rest) => Some(link == 4),
        _ => None,
    })?;
    if !on {
        return None;
    }
    // The base loses a question that comes too soon and may not answer again until it is reset.
    port.pause(Duration::from_millis(100));
    let level = question(port, &[0, 0x40, 0xaa], 1, |r| match *r {
        [0, level @ 0..=4, 0, ref rest @ ..] if zeros(rest) => Some(level),
        _ => None,
    })?;
    let (level, trust) = steps(level, 4);
    Some((level, Power::OnBattery, trust))
}

fn nova(r: &[u8], way: Way) -> Option<Option<Battery>> {
    let [0, 0xb0, link, first, second, third, ..] = *r else { return None };
    let (level, charger) = if way == Way::Nova5 { (second, third) } else { (first, second) };
    if link != 3 || (charger == 0 && matches!(way, Way::Nova7Steps | Way::Nova7)) {
        return Some(None);
    }
    let (level, trust) = match way {
        Way::Arctis7Plus => steps(level, 4),
        Way::Nova7Steps if level <= 4 => steps(level, 4),
        _ => (level.min(100), Trust::Exact),
    };
    let power = match charger {
        1 => Power::Charging,
        2 => plugged(level), // plugged in, but the battery takes no more
        _ => Power::OnBattery,
    };
    Some(Some((level, power, trust)))
}

/// The lower of the earbuds in use. The ones in the case say 0.
fn game_buds(r: &[u8]) -> Option<Option<Battery>> {
    let [0, 0xb0, _, _, left, right, left_level, right_level, ..] = *r else { return None };
    let in_use = [(left, left_level), (right, right_level)].into_iter().filter(|(state, _)| *state == 3);
    Some(in_use.map(|(_, level)| level).min().map(on_battery))
}

/// Works also with the headset off: the base knows the battery that it is charging.
fn base_station(r: &[u8], id: u8) -> Option<(Option<Battery>, Option<Battery>)> {
    let [first, 0xb0, _, _, _, _, level, spare, _, _, _, _, _, _, link, charger, ..] = *r else { return None };
    if first != id {
        return None;
    }
    let scale = |level: u8| match id {
        0x06 => (level <= 8).then(|| steps(level, 8)),
        _ => (level <= 100).then_some((level, Trust::Exact)),
    };
    let headset = scale(level).and_then(|(level, trust)| {
        let power = match (link, charger) {
            (1 | 2 | 4, _) => return None, // not paired, searching and off
            (_, 2) => Power::Charging,
            (_, 4) => plugged(level),
            (_, 8) => Power::OnBattery,
            _ => return None, // 1: the base does not know
        };
        Some((level, power, trust))
    });
    let spare = scale(spare).filter(|(level, _)| *level > 0).map(|(level, trust)| (level, plugged(level), trust));
    Some((headset, spare))
}

fn relay(r: &[u8], asked: u8, way: Way) -> Option<Option<Battery>> {
    match *r {
        // This is the receiver, which cannot reach the mouse or the keyboard.
        [0, 0x40, 0xff | 0x0f, ..] => Some(None),
        [0, echo, status, level, ..] if echo == asked && way == Way::AeroxGen2 => {
            let power = match status {
                1 => Power::Charging,
                2 => Power::Full,
                _ => Power::OnBattery,
            };
            // 0 is a mouse that is off and FF one that has not measured yet.
            Some((1..=100).contains(&level).then_some((level, power, Trust::Exact)))
        }
        [0, echo, value, ..] if echo == asked => Some(fives(value)),
        _ => None,
    }
}

/// From 1, empty, to 21, full. The top bit is on while it charges.
fn fives(value: u8) -> Option<Battery> {
    let level = match value & 0x7f {
        step @ 1..=21 => (step - 1) * 5,
        _ => return None, // seen with the mouse off
    };
    let power = if value & 0x80 == 0 { Power::OnBattery } else { plugged(level) };
    Some((level, power, Trust::Exact))
}

/// The last thing that the keyboard announced. It is the level only if nothing has happened since.
fn last_event(device: &HidDevice) -> Option<Battery> {
    let events = |c: &Collection| (c.caps.page, c.caps.usage, c.caps.input) == (0xffc1, 1, 65);
    match device.open(Access::Talk, events)?.get_input(0)?[..] {
        [0, 0x12, value, ..] => fives(value),
        _ => None,
    }
}

/// The answers do not repeat the question, so the other bytes are all there is to check.
fn rival(r: &[u8], way: Way) -> Option<Battery> {
    match *r {
        [0, level @ 1..=100, ref rest @ ..] if way == Way::Rival3 && zeros(rest) => Some(on_battery(level)),
        [0, level @ 1..=100, 0, charging @ 0..=1, ..] if way == Way::Rival650 => {
            let power = if charging == 1 { plugged(level) } else { Power::OnBattery };
            Some((level, power, Trust::Exact))
        }
        _ => None,
    }
}

fn rival_pro(r: &[u8]) -> Option<(Option<Battery>, Option<Battery>)> {
    let [0, 0x92, 0, level, _, spare, ..] = *r else { return None };
    let battery = |level: u8, power| (1..=100).contains(&level).then_some((level, power, Trust::Exact));
    Some((battery(level, Power::OnBattery), battery(spare, plugged(spare))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*};
    use Power::*;
    use Trust::*;

    const fn caps(page: u16, usage: u16, input: u16, output: u16, feature: u16) -> Caps {
        Caps { page, usage, input, output, feature }
    }

    // As Windows describes them.
    const OLD: Caps = caps(0xff43, 0x0202, 31, 31, 0);
    const PRO: Caps = caps(0xff00, 1, 33, 33, 1025);
    const NOVA: Caps = caps(0xffc0, 1, 65, 65, 515);
    const BASE: Caps = caps(0xffc0, 1, 64, 64, 1024);
    const MOUSE: Caps = caps(0xffc0, 1, 65, 65, 513);
    const APEX: Caps = caps(0xffc0, 1, 65, 65, 642);
    const EVENTS: Caps = caps(0xffc1, 1, 65, 0, 0);

    fn hex(text: &str) -> Vec<u8> {
        text.split_whitespace().map(|byte| u8::from_str_radix(byte, 16).unwrap()).collect()
    }

    /// Follow a whole conversation, to the last step.
    fn follow(product: u16, all: &[Caps], steps: &[Step]) -> Vec<Reading> {
        let device = fake::device_with(VENDOR, product, all, steps);
        assert!(supports(&device), "{product:04x}");
        let readings = read(&device);
        assert_eq!(device.fake.as_ref().unwrap().left(), 0, "{product:04x} left something to ask");
        readings
    }

    /// One question with one answer.
    fn one(product: u16, caps: Caps, question: &str, answer: &str) -> Vec<Reading> {
        follow(product, &[caps], &[Write(hex(question)), Input(hex(answer))])
    }

    type State = (Option<u8>, Power, Trust);

    const OFF: State = (None, OnBattery, Exact);

    fn state(reading: &Reading) -> State {
        (reading.level, reading.power, reading.trust)
    }

    /// Made up from the layout.
    #[test]
    fn arctis_1_and_7() {
        for (product, question, answer, level) in [
            (0x12b3, "06 12", "06 12 03 32 00", Some(50)),
            (0x12d7, "06 12", "06 12 03 32 01", Some(50)), // the last byte is the microphone
            (0x12b6, "06 12", "06 12 01 32 00", None),
            (0x12ad, "06 18", "06 18 13", Some(19)),
            (0x12ad, "06 18", "06 18 69", Some(100)), // it goes over 100 sometimes
            (0x1260, "06 18", "06 18 00", None),
        ] {
            assert_eq!(state(&one(product, OLD, question, answer)[0]), (level, OnBattery, Exact), "{answer}");
        }
    }

    /// From the change "space Arctis 7 status requests" in Linux.
    #[test]
    fn arctis_7_does_not_believe_the_first_3() {
        for (second, level) in [("06 18 40", 64), ("06 18 03", 3)] {
            let steps = [
                Write(hex("06 18")),
                Input(hex("06 14 03")), // for another program
                Input(hex("06 18 03")),
                Write(hex("06 18")),
                Input(hex(second)),
            ];
            assert_eq!(follow(0x12ad, &[OLD], &steps)[0].level, Some(level));
        }
    }

    #[test]
    fn arctis_9_knows_its_voltage() {
        for (answer, expected) in [
            // Recorded on Windows (HeadsetControl #611).
            ("00 aa 01 01 77 00 00 00 00 ee", (Some(35), OnBattery, Voltage)),
            ("00 aa 03 01 9c", OFF),
            // Made up from the layout.
            ("00 aa 01 01 9c 01", (Some(100), Charging, Voltage)),
            ("00 aa 01 01 60 00", (Some(0), OnBattery, Voltage)),
            ("00 55 00", OFF),
        ] {
            assert_eq!(state(&one(0x12c2, NOVA, "00 20", answer)[0]), expected, "{answer}");
        }
    }

    /// Recorded by owners (HaloBattery #389 and #770, BatteryTray #81 and battery-hub #649).
    #[test]
    fn arctis_pro_wireless() {
        let steps = [
            Write(hex("00 41 aa")),
            Input(hex("00 02 00")), // the level that another program asked for
            Input(hex("00 04 02")),
            Write(hex("00 40 aa")),
            Input(hex("00 04 02")),
            Input(hex("00 00 00 00 03 0a")),
            Input(hex("00 03 00")),
        ];
        assert_eq!(state(&follow(0x1290, &[PRO], &steps)[0]), (Some(75), OnBattery, Steps));
        assert_eq!(state(&one(0x1290, PRO, "00 41 aa", "00 02 02")[0]), OFF);
    }

    #[test]
    fn nova_7_and_arctis_7_plus() {
        for (product, answer, expected) in [
            // Recorded by owners. The headsets that are off come with their last level.
            (0x2206, "00 b0 03 03 03 64 64 00 00 00 2e 30 30", (Some(75), OnBattery, Steps)),
            (0x220e, "00 b0 03 03 01 01 64 00", (Some(75), Charging, Steps)),
            (0x220e, "00 b0 01 00 00 00", OFF),
            (0x22a1, "00 b0 03 64 03 63 64 00 00 01 00", (Some(100), OnBattery, Exact)),
            (0x22a1, "00 b0 02 49 03 1e 64 00 00", OFF),
            (0x22a5, "00 b0 02 48 00 64 64 00 00", OFF),
            (0x227e, "00 b0 03 64 02 64 64 00 00 01", (Some(100), Full, Exact)),
            (0x227e, "00 b0 03 51 01 64 64", (Some(81), Charging, Exact)),
            (0x227e, "00 b0 03 2b 03 64 64", (Some(43), OnBattery, Exact)),
            // Made up from the layout.
            (0x12f2, "00 b0 03 04 02 64 64", (Some(100), Full, Steps)),
            (0x220e, "00 b0 03 02 00 64 64 00", (Some(50), OnBattery, Steps)),
            (0x2212, "00 b0 03 05 03 64 64 00", (Some(100), OnBattery, Steps)),
            (0x2202, "00 b0 03 03 00 64 64", OFF),
            (0x22a1, "00 b0 03 49 00 64 64", OFF),
            (0x227e, "00 b0 03 03 03 64 64", (Some(3), OnBattery, Exact)),
            (0x2258, "00 b0 03 04 03", (Some(100), OnBattery, Steps)),
            (0x2258, "00 b0 03 57 01", (Some(87), Charging, Exact)),
        ] {
            assert_eq!(state(&one(product, NOVA, "00 b0", answer)[0]), expected, "{product:04x}: {answer}");
        }
    }

    /// Recorded by owners.
    #[test]
    fn nova_5_and_3_wireless() {
        for (product, answer, expected) in [
            (0x2232, "00 b0 03 03 2f 03 00", (Some(47), OnBattery, Exact)),
            (0x2253, "00 b0 03 02 42 01 64", (Some(66), Charging, Exact)),
            (0x226d, "00 b0 03 02 47 03 64 64", (Some(71), OnBattery, Exact)),
            (0x2269, "00 b0 03 00 1b 00", (Some(27), OnBattery, Exact)),
            (0x2269, "00 b0 03 00 40 01", (Some(64), Charging, Exact)),
            (0x2269, "00 b0 02 00 40 00", OFF),
        ] {
            assert_eq!(state(&one(product, NOVA, "00 b0", answer)[0]), expected, "{product:04x}: {answer}");
        }
        let cable = &one(0x2230, NOVA, "00 b0", "00 b0 03 03 20 01")[0];
        assert_eq!((cable.id.as_str(), cable.wired, cable.level), ("1038:2232", true, Some(32)));
    }

    #[test]
    fn the_lower_earbud_in_use_counts() {
        for (product, answer, level) in [
            // Recorded by owners.
            (0x230a, "00 b0 01 01 03 03 35 36 03 01 00 00 3c", Some(53)),
            (0x2317, "00 b0 01 01 03 03 0c 56 0a", Some(12)),
            // Made up from the layout: one in the case, and both.
            (0x230a, "00 b0 01 01 02 03 00 36", Some(54)),
            (0x230a, "00 b0 01 01 02 02 00 00", None),
        ] {
            assert_eq!(one(product, NOVA, "00 b0", answer)[0].level, level, "{answer}");
        }
    }

    /// The spare battery is there also with the headset off.
    #[test]
    fn base_stations_have_two_batteries() {
        let spare = |level, power| Some((level, power));
        for (product, answer, headset, spare) in [
            // Recorded by owners.
            (0x12e5, "06 b0 00 00 01 00 06 08 0a 00 00 0a 04 00 08 08", (Some(75), OnBattery), spare(100, Full)),
            (0x12e5, "06 b0 00 00 01 00 00 08 0a 00 00 0a 04 00 04 01", (None, OnBattery), spare(100, Full)),
            (0x2270, "01 b0 00 00 01 00 63 1a 08 01 02 0a 03 00 08 08 03", (Some(99), OnBattery), spare(26, Charging)),
            (0x2290, "01 b0 00 00 04 01 30 3c 08 01 00 0a 05 00 08 08 03", (Some(48), OnBattery), spare(60, Charging)),
            (0x2244, "01 b0 00 00 01 00 1e 64 08 00 02 03 05 00 08 02 03", (Some(30), Charging), spare(100, Full)),
            (0x2244, "01 b0 00 00 01 00 00 64 08 00 02 03 05 00 04 01 03", (None, OnBattery), spare(100, Full)),
            // Made up from the layout.
            (0x225d, "06 b0 00 00 01 00 03 00 0a 00 00 0a 04 00 08 02", (Some(37), Charging), None),
            (0x2244, "01 b0 00 00 01 00 64 00 08 00 02 03 05 00 08 04 03", (Some(100), Full), None),
            (0x2244, "01 b0 00 00 01 00 65 ff 08 00 02 03 05 00 08 08 03", (None, OnBattery), None),
            (0x12e0, "06 b0 00 00 01 00 09 ff 0a 00 00 0a 04 00 08 08", (None, OnBattery), None),
            (0x12e0, "06 b0 00 00 01 00 05 04 0a 00 00 0a 04 00 04 08", (None, OnBattery), spare(50, Charging)),
            (0x12e0, "06 b0 00 00 01 00 05 04 0a 00 00 0a 04 00 08 01", (None, OnBattery), spare(50, Charging)),
        ] {
            let readings = one(product, BASE, &answer[..5], answer);
            assert_eq!((readings[0].level, readings[0].power), headset, "{answer}");
            assert_eq!(readings.get(1).map(|r| (r.level.unwrap(), r.power)), spare, "{answer}");
            assert!(readings.iter().skip(1).all(|r| r.id == format!("1038:{product:04x}:spare")));
        }
    }

    #[test]
    fn mice_and_keyboards_through_the_receiver_and_on_the_cable() {
        for (product, caps, answer, expected) in [
            // Recorded by owners (PeriHub #596, krisgfx9's BatteryHub, OpenMouse, rivalcfg #276, sanshoku, aw2p's APEX
            // and HallJoy #13).
            (0x1852, MOUSE, "00 d2 15 31 31 2e 34", (Some(100), OnBattery)),
            (0x1878, MOUSE, "00 d2 0a", (Some(45), OnBattery)),
            (0x183a, MOUSE, "00 92 95", (Some(100), Full)),
            (0x187a, MOUSE, "00 92 8b", (Some(50), Charging)),
            (0x1890, MOUSE, "00 d2 00 61 00", (Some(97), OnBattery)),
            (0x1892, MOUSE, "00 92 01 23 00", (Some(35), Charging)),
            (0x1892, MOUSE, "00 92 02 64 00", (Some(100), Full)),
            (0x1892, MOUSE, "00 92 01 ff 00", (None, OnBattery)),
            (0x1644, APEX, "00 d2 14", (Some(95), OnBattery)),
            (0x1624, APEX, "00 d2 14 00 00 02", (Some(95), OnBattery)),
            (0x1626, APEX, "00 92 8d 00 20 a8 36 04 00 30", (Some(60), Charging)),
            // Worked out from the "630 %" of a mouse that was off (OpenMouse #424 and #454).
            (0x1852, MOUSE, "00 d2 ff", (None, OnBattery)),
            // Made up from the layout.
            (0x1840, MOUSE, "00 d2 01", (Some(0), OnBattery)),
            (0x1840, MOUSE, "00 d2 00", (None, OnBattery)),
            (0x1890, MOUSE, "00 d2 00 00 00", (None, OnBattery)),
        ] {
            let reading = &one(product, caps, &answer[..5], answer)[0];
            assert_eq!((reading.level, reading.power), expected, "{product:04x}: {answer}");
            assert_eq!(reading.wired, answer.starts_with("00 92"));
            assert_eq!(reading.id, format!("1038:{:04x}", if reading.wired { product - 2 } else { product }));
        }
    }

    /// Recorded by owners.
    #[test]
    fn a_receiver_that_reaches_nobody_is_asked_once() {
        for (product, caps, answer) in
            [(0x1838, MOUSE, "00 40 ff 01"), (0x1890, MOUSE, "00 40 ff 00 00"), (0x1624, APEX, "00 40 0f 00 20")]
        {
            assert_eq!(state(&one(product, caps, "00 d2", answer)[0]), OFF);
        }
    }

    #[test]
    fn a_lost_answer_is_asked_again() {
        let steps = [
            Write(hex("00 d2")),
            Input(hex("00 2b 00")), // another program changed a setting
            Input(hex("00 92 95")), // the answer to another question
            Silence,
            Write(hex("00 d2")),
            Input(hex("00 d2 04")),
        ];
        let reading = &follow(0x1858, &[MOUSE], &steps)[0];
        assert_eq!((reading.level, reading.name.as_str()), (Some(15), "SteelSeries Aerox 9 Wireless"));
    }

    /// The announcements were recorded by owners (HaloBattery #770 and ferloom's BatteryHub #146).
    #[test]
    fn an_apex_that_does_not_answer_may_have_announced_its_level() {
        let silent = |question: &str| -> Vec<Step> { (0..3).flat_map(|_| [Write(hex(question)), Silence]).collect() };
        for (product, question, event, expected) in [
            (0x1630, "00 d2", "00 12 13", (Some(90), OnBattery)),
            (0x1632, "00 92", "00 12 94", (Some(95), Charging)),
            (0x1624, "00 d2", "00 12 11", (Some(80), OnBattery)),
            (0x1630, "00 d2", "00 bc 00", (None, OnBattery)), // about something else
            (0x1624, "00 d2", "00 01 05", (None, OnBattery)), // the brightness
        ] {
            let steps = [silent(question), vec![Input(hex(event))]].concat();
            let reading = &follow(product, &[APEX, EVENTS], &steps)[0];
            assert_eq!((reading.level, reading.power), expected, "{event}");
        }
        assert_eq!(follow(0x1624, &[APEX], &silent("00 d2"))[0].level, None);
        assert_eq!(follow(0x1644, &[APEX, EVENTS], &silent("00 d2"))[0].level, None);
    }

    /// The 30 % and the 67 % were recorded by owners (Device-Battery-Info #38 and PeriHub #590).
    #[test]
    fn rival_3_and_650() {
        for (product, answers, expected) in [
            (0x1830, &["00 1e"][..], (Some(30), OnBattery)),
            (0x1872, &["00 33 2e 32 34", "00 43"], (Some(67), OnBattery)), // a firmware version first
            (0x1726, &["00 28 00 00"], (Some(40), OnBattery)),
            (0x172b, &["00 28 00 01"], (Some(40), Charging)),
        ] {
            let steps: Vec<Step> = [Write(hex("00 aa 01"))].into_iter().chain(answers.iter().map(|a| Input(hex(a)))).collect();
            let reading = &follow(product, &[MOUSE], &steps)[0];
            assert_eq!((reading.level, reading.power), expected, "{answers:?}");
        }
        // Nothing but zeros is not a level.
        let steps = [Write(hex("00 aa 01")), Silence, Write(hex("00 aa 01")), Input(hex("00")), Silence];
        assert_eq!(state(&follow(0x1830, &[MOUSE], &steps)[0]), OFF);
    }

    /// Made up from the layout.
    #[test]
    fn rival_pro_and_sensei_pro_share_the_receiver() {
        let readings = one(0x1880, MOUSE, "00 92", "00 92 00 50 00 1e");
        assert_eq!((readings[0].level, readings[0].name.as_str()), (Some(80), "SteelSeries Rival Pro"));
        assert_eq!((readings[1].level, readings[1].power), (Some(30), Charging));
        assert_eq!(one(0x1880, MOUSE, "00 92", "00 92 00 50 00 00").len(), 1);

        let mut device = fake::device(VENDOR, 0x1880, MOUSE, &[Write(hex("00 92")), Input(hex("00 92 00 50"))]);
        device.label = "Sensei Pro".into();
        assert_eq!(read(&device)[0].name, "SteelSeries Sensei Pro");
    }

    /// Whatever it is, a device in silence stays in the list without a level.
    #[test]
    fn silence_means_off() {
        for (product, caps, question, tries) in [
            (0x12b3, OLD, "06 12", 1),
            (0x12ad, OLD, "06 18", 1),
            (0x12c2, NOVA, "00 20", 1),
            (0x1290, PRO, "00 41 aa", 1),
            (0x2202, NOVA, "00 b0", 1),
            (0x2232, NOVA, "00 b0", 1),
            (0x230a, NOVA, "00 b0", 1),
            (0x12e0, BASE, "06 b0", 1),
            (0x2244, BASE, "01 b0", 1),
            (0x1838, MOUSE, "00 d2", 3),
            (0x1890, MOUSE, "00 d2", 3),
            (0x1880, MOUSE, "00 92", 2),
        ] {
            let steps: Vec<Step> = (0..tries).flat_map(|_| [Write(hex(question)), Silence]).collect();
            let readings = follow(product, &[caps], &steps);
            assert_eq!((readings.len(), state(&readings[0])), (1, OFF), "{product:04x}");
            assert!(readings[0].certain);
        }
    }

    #[test]
    fn answers_for_other_questions_are_ignored() {
        for (product, caps, foreign, good) in [
            (0x12b3, OLD, "06 30 01 32", "06 12 03 32"),
            (0x22a1, NOVA, "00 10 30 2e 30 31", "00 b0 03 32 03"),
            (0x2232, NOVA, "00 a0 03 03 14 03", "00 b0 03 03 32 03"),
            (0x230a, NOVA, "00 45 64 64 03 03 01 01", "00 b0 01 01 03 03 32 33"),
            (0x12e0, BASE, "06 20 03 00 00 00 01 01 00 00 00 00 00 00 08 08", "06 b0 00 00 00 00 04 00 00 00 00 00 00 00 08 08"),
            (0x2244, BASE, "01 20 03 00 00 00 11 11 00 00 00 00 00 00 08 08", "01 b0 00 00 00 00 32 00 00 00 00 00 00 00 08 08"),
            (0x1890, MOUSE, "00 11 00 20", "00 d2 00 32"),
        ] {
            let steps = [Write(hex(&good[..5])), Input(hex(foreign)), Input(hex(good))];
            assert_eq!(follow(product, &[caps], &steps)[0].level, Some(50), "{product:04x}");
        }
        // The other base stations put another number in front.
        let steps = [
            Write(hex("06 b0")),
            Input(hex("01 b0 00 00 00 00 08 00 00 00 00 00 00 00 08 08")),
            Input(hex("06 b0 00 00 00 00 04 00 00 00 00 00 00 00 08 08")),
        ];
        assert_eq!(follow(0x12e0, &[BASE], &steps)[0].level, Some(50));
        let steps = [Write(hex("00 20")), Input(hex("00 06 01 0c 7f 02 01")), Input(hex("00 aa 01 01 7f"))];
        assert_eq!(follow(0x12c2, &[NOVA], &steps)[0].level, Some(50));
    }

    #[test]
    fn every_product_is_there_once_and_is_never_a_wired_one() {
        let mut all: Vec<u16> = PRODUCTS.iter().flat_map(|p| [Some(p.receiver), p.cable]).flatten().collect();
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count);

        for product in [
            0x12cb, 0x12cd, 0x12fa, 0x12ec, 0x1250, 0x12aa, 0x1252, 0x1280, 0x1282, // wired headsets
            0x12c4, 0x1294, // the audio half of a receiver
            0x12f4, 0x22a4, // maybe a headset on its cable
            0x2246, 0x2247, 0x2272, // a base station in the port for the console
            0x12b4, 0x2203, // in the middle of an update
            0x1836, 0x1850, 0x1642, 0x161c, // wired mice and keyboards
            0x0000,
        ] {
            for caps in [OLD, PRO, NOVA, BASE, MOUSE, APEX] {
                assert!(!supports(&fake::device(VENDOR, product, caps, &[])), "{product:04x}");
            }
        }
    }

    #[test]
    fn only_the_right_collection_over_usb() {
        let fits = |product, caps| supports(&fake::device(VENDOR, product, caps, &[]));
        assert!(fits(0x12c2, NOVA) && fits(0x12c2, Caps { output: 515, ..NOVA }) && !fits(0x12c2, Caps { output: 0, ..NOVA }));
        assert!(!fits(0x2202, Caps { output: 515, ..NOVA }));
        for (product, good) in [(0x12b3, OLD), (0x1290, PRO), (0x2202, NOVA), (0x12e0, BASE), (0x1838, MOUSE), (0x1630, APEX)] {
            assert!(fits(product, good));
            assert!(!fits(product, Caps { page: 0x000c, ..good }));
            assert!(!fits(product, Caps { usage: 0x0003, ..good }));
            assert!(!fits(product, Caps { input: good.input - 1, ..good }));
            assert!(!fits(product, Caps { output: 0, ..good }));
            let mut device = fake::device(VENDOR, product, good, &[]);
            device.bus = Bus::Bluetooth;
            assert!(!supports(&device));
            device.bus = Bus::Usb;
            device.vendor = 0x046d;
            assert!(!supports(&device));
        }
    }

    /// A report can be shorter than its layout, and nothing may break.
    #[test]
    fn short_answers_are_not_answers() {
        for length in 0..16 {
            let report = |start: &str| [hex(start), vec![0; 16]].concat()[..length].to_vec();
            for way in [Way::Arctis7Plus, Way::Nova7Steps, Way::Nova7, Way::Nova5] {
                assert!(length > 5 || nova(&report("00 b0"), way).is_none());
            }
            for way in [Way::Aerox, Way::AeroxGen2] {
                assert!(length > 2 || relay(&report("00 d2"), 0xd2, way).is_none());
            }
            for way in [Way::Rival3, Way::Rival650] {
                assert!(length > 1 || rival(&report("00 aa"), way).is_none());
            }
            assert!(length > 3 || arctis_1(&report("06 12")).is_none());
            assert!(length > 1 || arctis_9(&report("00 aa")).is_none());
            assert!(length > 7 || game_buds(&report("00 b0")).is_none());
            assert!(length > 5 || rival_pro(&report("00 92")).is_none());
            assert!(base_station(&report("06 b0"), 0x06).is_none());
        }
    }
}
