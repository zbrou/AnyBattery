//! Corsair: VOID, HS and Virtuoso headsets, and SLIPSTREAM mice and keyboards.
//!
//! There are three generations, and each one is asked in its own way:
//!
//! - VOID, VOID PRO, VOID ELITE and HS70 headsets answer the report `C9 64` with everything.
//! - What came since 2019 speaks the protocol that ckb-next calls Bragi. A device has numbered
//!   properties: `0F` is the level in tenths of a percent, `10` the state of the charge and `12`
//!   the product number. A receiver hands the question over to one of its seven slots, and its own
//!   property `36` says which slots are in use. The question has three wrappings, see [`Dialect`].
//! - The Dark Core RGB and the K63 Wireless only know critical, low, medium and high.
//!
//! Nothing but "get" is sent. iCUE and most open programs put the device in "software mode" first,
//! which takes the lighting, the DPI and some keys away from it. Reading does not need that: fwupd,
//! BatteryWatch and PeriHub get these properties from devices that stay in their normal mode, which
//! even refuses to change anything.
//!
//! A Bragi answer does not say which property it brings, and Windows gives every answer to every
//! program that has the device open. So a value only counts when it makes sense for the question,
//! and the level is asked twice.
//!
//! Where the facts come from:
//!
//! - <https://github.com/ckb-next/ckb-next>, `src/daemon/bragi_proto.h` and `nxp_proto.h`
//! - <https://github.com/jurkovic-nikola/OpenLinkHub>, `src/devices`
//! - <https://github.com/fwupd/fwupd/tree/main/plugins/corsair>
//! - <https://github.com/Sapd/HeadsetControl>, and `drivers/hid/hid-corsair-void.c` in Linux
//! - answers of real devices on Windows: <https://github.com/HeyOkay/HaloBattery> (issues 170, 176,
//!   204, 411, 543 and 729), <https://github.com/ferloom/Wireless-Device-Battery-Monitor> (611 and 994),
//!   <https://github.com/hex-dump/perihub/issues/519>, <https://github.com/battery-hub/battery-hub/issues/387>
//!   and <https://github.com/chrisingram22/hs80-battery-widget>

use super::{Driver, id_of};
use crate::hid::{self, Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading, Trust};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "corsair", supports, read };

const CORSAIR: u16 = 0x1b1c;
/// Answers take 10 to 60 ms, also the ones that go over the radio.
const ANSWER: Duration = Duration::from_millis(300);

/// How a product is asked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dialect {
    /// VOID and HS70.
    Void,
    /// Dark Core RGB and K63 Wireless, "NXP" in ckb-next.
    Nxp,
    /// Bragi in numbered reports: `02` asks and `01` answers.
    Numbered,
    /// Bragi without report number: mice, keyboards and their receivers.
    Plain,
    /// Bragi for SLIPSTREAM v2, with the state of the radio and the number of a session. A Sabre v3 PRO
    /// kept losing its connection while a program used the old wrapping. The receiver for many models
    /// may have no session open. Opening one is not a question, so then there is no level.
    V2(u8),
}

impl Dialect {
    /// The collection for questions, and the only one that is written to. A Scimitar Elite SE that got
    /// one on its keyboard collection restarted without its settings until it was switched off and on.
    fn fits(self, collection: &Collection) -> bool {
        let caps = collection.caps;
        match self {
            Dialect::Void => (caps.page, caps.usage) == (0xffc5, 1) && caps.input >= 5 && caps.output >= 2,
            Dialect::Nxp => (caps.page, caps.usage, caps.feature) == (0xffc2, 4, 65),
            Dialect::Numbered => (caps.page, caps.usage, caps.input, caps.output) == (0xff42, 1, 64, 64),
            // Nearly always 65. Some keyboards have 513 or 1025 on their cable.
            Dialect::Plain | Dialect::V2(_) => (caps.page, caps.usage) == (0xff42, 1) && caps.input >= 65 && caps.output >= 65,
        }
    }
}

/// A model with all its product numbers. Each colour and each revision may have another one.
struct Device {
    dialect: Dialect,
    kind: Kind,
    name: &'static str,
    /// On its own cable. It says the same number through a receiver.
    own: &'static [u16],
    /// Receivers that are sold with it.
    receivers: &'static [u16],
}

impl Device {
    /// The number that stands for the model in the settings, on the cable and on any receiver.
    fn identity(&self) -> u16 {
        self.own.first().or(self.receivers.first()).copied().unwrap_or_default()
    }
}

const fn headset(dialect: Dialect, name: &'static str, own: &'static [u16], receivers: &'static [u16]) -> Device {
    Device { dialect, kind: Kind::Headset, name, own, receivers }
}

const fn mouse(dialect: Dialect, name: &'static str, own: &'static [u16], receivers: &'static [u16]) -> Device {
    Device { dialect, kind: Kind::Mouse, name, own, receivers }
}

const fn keyboard(dialect: Dialect, name: &'static str, own: &'static [u16], receivers: &'static [u16]) -> Device {
    Device { dialect, kind: Kind::Keyboard, name, own, receivers }
}

/// Only models with a battery. The VOID and HS lines also have wired versions with similar numbers.
const DEVICES: &[Device] = &[
    headset(Dialect::Void, "Corsair VOID RGB Wireless", &[], &[0x0a0c, 0x0a2b, 0x1b23, 0x1b25, 0x1b27]),
    headset(Dialect::Void, "Corsair VOID PRO RGB Wireless", &[], &[0x0a14, 0x0a16, 0x0a1a]),
    headset(Dialect::Void, "Corsair VOID RGB ELITE Wireless", &[], &[0x0a51, 0x0a55, 0x0a75]),
    headset(Dialect::Void, "Corsair HS70 Wireless", &[], &[0x0a38]),
    headset(Dialect::Void, "Corsair HS70 PRO Wireless", &[], &[0x0a4f]),
    headset(Dialect::Numbered, "Corsair Virtuoso RGB Wireless", &[0x0a41, 0x0a43, 0x0a5a], &[0x0a42, 0x0a44, 0x0a4c, 0x0a5c]),
    headset(Dialect::Numbered, "Corsair Virtuoso RGB Wireless SE", &[0x0a3d, 0x0a3f], &[0x0a3e, 0x0a40]),
    headset(Dialect::Numbered, "Corsair Virtuoso RGB Wireless XT", &[0x0a62, 0x0a76], &[0x0a64, 0x0a78]),
    headset(Dialect::Numbered, "Corsair Virtuoso MAX Wireless", &[0x2a00, 0x2a01], &[0x2a02, 0x2a03]),
    headset(Dialect::Numbered, "Corsair HS55 Wireless", &[0x0a8e], &[0x0a8f]),
    headset(Dialect::Numbered, "Corsair HS55 Wireless CORE", &[0x0a94], &[0x0a95]),
    headset(Dialect::Numbered, "Corsair HS65 Wireless", &[0x0a91], &[0x0a92]),
    headset(Dialect::Numbered, "Corsair HS80 RGB Wireless", &[0x0a69, 0x0a71], &[0x0a6b, 0x0a73]),
    headset(Dialect::Numbered, "Corsair HS80 MAX Wireless", &[0x0a96, 0x2a0b, 0x2a0e], &[0x0a97, 0x2a0c, 0x2a0f]),
    headset(Dialect::Numbered, "Corsair HS80 v2 MAX Wireless", &[0x2a1b], &[0x2a1a]),
    headset(Dialect::Numbered, "Corsair VOID Wireless v2", &[0x2a09], &[0x2a08]),
    headset(Dialect::Numbered, "Corsair VOID v2 MAX Wireless", &[0x2a10, 0x2a07], &[0x2a12, 0x2a05]),
    mouse(Dialect::Nxp, "Corsair Dark Core RGB", &[0x1b35], &[0x1b64]),
    mouse(Dialect::Nxp, "Corsair Dark Core RGB SE", &[0x1b4b], &[0x1b51]),
    mouse(Dialect::Plain, "Corsair Dark Core RGB PRO", &[0x1b80], &[0x1b81]),
    mouse(Dialect::Plain, "Corsair Dark Core RGB PRO SE", &[0x1b7e], &[0x1b7f]),
    mouse(Dialect::Plain, "Corsair Darkstar Wireless", &[0x1bb2], &[]),
    mouse(Dialect::Plain, "Corsair Harpoon RGB Wireless", &[0x1b5e], &[0x1b65]),
    mouse(Dialect::Plain, "Corsair Harpoon v2 Wireless", &[0x2b2e], &[]),
    mouse(Dialect::Plain, "Corsair Ironclaw RGB Wireless", &[0x1b4c], &[0x1b66]),
    mouse(Dialect::Plain, "Corsair Ironclaw Wireless SE", &[0x2b32], &[]),
    mouse(Dialect::Plain, "Corsair Katar Elite Wireless", &[0x1bba], &[]),
    mouse(Dialect::Plain, "Corsair Katar PRO Wireless", &[0x1bae], &[0x1b94]),
    mouse(Dialect::Plain, "Corsair M55 Wireless", &[0x1bfb, 0x2b1e], &[]),
    mouse(Dialect::Plain, "Corsair M65 RGB Ultra Wireless", &[0x1bb5, 0x1bd6], &[]),
    mouse(Dialect::Plain, "Corsair M75 Air Wireless", &[0x1bf2], &[]),
    mouse(Dialect::Plain, "Corsair M75 Wireless", &[0x1bf1, 0x2b08], &[]),
    mouse(Dialect::Plain, "Corsair Nightsabre Wireless", &[0x1bb8], &[]),
    mouse(Dialect::Plain, "Corsair Sabre RGB PRO Wireless", &[0x1b98], &[]),
    mouse(Dialect::Plain, "Corsair Scimitar Elite Wireless SE", &[0x2b22], &[]),
    mouse(Dialect::Plain, "Corsair Scimitar RGB Elite Wireless", &[0x1bdb], &[]),
    mouse(Dialect::V2(1), "Corsair Nightsword v2 Wireless SD", &[0x2b1c], &[]),
    mouse(Dialect::V2(1), "Corsair Sabre v3 PRO", &[0x2b43, 0x2b3f, 0x2b40, 0x2b41, 0x2b44, 0x2b45], &[0x2b42]),
    keyboard(Dialect::Nxp, "Corsair K63 Wireless", &[0x1b45, 0x1b8c], &[0x1b50, 0x1b8f]),
    keyboard(Dialect::Plain, "Corsair K57 RGB Wireless", &[0x1b6e], &[0x1b62]),
    keyboard(Dialect::Plain, "Corsair K65 PLUS Wireless", &[0x2b10, 0x2b11, 0x2b12, 0x2b23, 0x2b36, 0x2b37], &[0x2b07]),
    keyboard(Dialect::Plain, "Corsair K70 CORE TKL Wireless", &[0x2b02], &[]),
    keyboard(Dialect::Plain, "Corsair K70 PRO Mini Wireless", &[0x1bb6, 0x1bd3], &[]),
    keyboard(Dialect::Plain, "Corsair K100 Air Wireless", &[0x1bab], &[]),
    keyboard(Dialect::Plain, "Corsair MAKR 75", &[0x2b04], &[]),
    keyboard(Dialect::V2(0), "Corsair Vanguard 96 Wireless", &[0x2b0f], &[]),
    keyboard(Dialect::V2(1), "Corsair Vanguard Air 99 Wireless", &[0x2b21], &[]),
];

/// Receivers that come with many models.
const HUBS: &[(u16, Dialect)] =
    &[(0x1ba6, Dialect::Plain), (0x1bdc, Dialect::Plain), (0x2b00, Dialect::Plain), (0x2b1b, Dialect::V2(1))];

/// Shown only once they give a level. Nobody has published an answer of the HS55 CORE or the HS65, the
/// wireless module of the MAKR 75 is optional, and one source takes the Katar Elite for a wired mouse.
const UNSURE: &[u16] = &[0x0a94, 0x0a91, 0x2b04, 0x1bba];

fn owner(product: u16) -> Option<&'static Device> {
    DEVICES.iter().find(|d| d.own.contains(&product))
}

fn sold_with(receiver: u16) -> Option<&'static Device> {
    DEVICES.iter().find(|d| d.receivers.contains(&receiver))
}

fn hub(receiver: u16) -> Option<Dialect> {
    HUBS.iter().find(|(number, _)| *number == receiver).map(|(_, dialect)| *dialect)
}

fn supports(device: &HidDevice) -> bool {
    let model = owner(device.product).or(sold_with(device.product));
    let dialect = model.map(|m| m.dialect).or(hub(device.product));
    device.vendor == CORSAIR && device.bus == Bus::Usb && dialect.is_some_and(|dialect| device.has(|c| dialect.fits(c)))
}

fn read(device: &HidDevice) -> Vec<Reading> {
    if let Some(model) = owner(device.product) {
        return vec![reading(model.identity(), on_cable(device, model.dialect)).wired(true)];
    }
    let Some(model) = sold_with(device.product) else {
        return hub(device.product).map_or(Vec::new(), |dialect| behind(device, dialect, None));
    };
    match model.dialect {
        Dialect::Void => vec![reading(model.identity(), void(device))],
        Dialect::Nxp => vec![reading(model.identity(), nxp(device))],
        dialect => behind(device, dialect, Some(model)),
    }
}

/// Percentage, what it is doing, and how much to trust it.
type Battery = (u8, Power, Trust);

fn reading(product: u16, battery: Option<Battery>) -> Reading {
    let (name, kind) = match DEVICES.iter().find(|d| d.identity() == product) {
        Some(model) => (model.name, model.kind),
        None if matches!(product >> 8, 0x0a | 0x2a) => ("Corsair wireless headset", Kind::Headset),
        None => ("Corsair wireless device", Kind::Other),
    };
    let mut reading = Reading::new(id_of(CORSAIR, product), name, kind);
    if UNSURE.contains(&product) {
        reading = reading.unsure();
    }
    match battery {
        Some((level, power, trust)) => reading.level(level).power(power).trust(trust),
        None => reading,
    }
}

/// While they charge, all of them follow the charger and show too much: a VOID jumps to 100 % and an
/// HS80 MAX goes from 43 to 72 % in three minutes. So that is an approximation, and never full.
fn gauge(level: u8, power: Power) -> Battery {
    match power {
        Power::Charging => (level.min(99), power, Trust::Voltage),
        _ => (level.min(100), power, Trust::Exact),
    }
}

// ---- VOID and HS70

fn void(device: &HidDevice) -> Option<Battery> {
    let mut port = device.open(Access::Talk, |c| Dialect::Void.fits(c))?;
    let mut ask = || hid::ask(&mut *port, &[0xc9, 0x64], ANSWER, void_answer);
    ask().or_else(ask).flatten()
}

/// `64`, a button, the level with the raised microphone in the top bit, the radio and the state. The
/// headset also sends it on its own. `65` and `66` are answers to other questions.
///
/// The radio is 177 when all is well, and 38, 49, 51 or 52 while the receiver looks for the headset.
/// The states are off, normal, low, critical, full and charging. HeadsetControl also takes "full" for
/// charging, so it needs a full level too.
fn void_answer(report: &[u8]) -> Option<Option<Battery>> {
    let &[0x64, _, level, radio, state, ..] = report else { return None };
    let level = level & 0x7f;
    let power = match (radio, state) {
        (38 | 49 | 51 | 52, _) => return Some(None),
        (_, 1..=3) => Power::OnBattery,
        (_, 4) if level >= 100 => Power::Full,
        (_, 4 | 5) => Power::Charging,
        _ => return Some(None),
    };
    Some(Some(gauge(level, power)))
}

// ---- Dark Core RGB and K63 Wireless

fn nxp(device: &HidDevice) -> Option<Battery> {
    const QUESTION: [u8; 3] = [0, 0x0e, 0x50];
    let mut port = device.open(Access::Talk, |c| Dialect::Nxp.fits(c))?;
    if port.set_feature(&QUESTION) {
        for _ in 0..3 {
            port.pause(Duration::from_millis(20));
            // Behind the report number there may still be the answer to somebody else.
            if let Some(answer) = port.get_feature(0).and_then(|r| nxp_answer(r.get(1..)?)) {
                return answer;
            }
        }
    }
    // The other way, the one of ckb-next: a normal report. The answer comes out of the first interface,
    // where the ones for iCUE were seen.
    let mut news = device.open(Access::Talk, |c| (c.caps.page, c.caps.usage) == (0xffc2, 3))?;
    news.flush();
    if !port.write(&QUESTION) {
        return None;
    }
    hid::wait_for(&mut *news, ANSWER, &mut nxp_answer).flatten()
}

/// The question again, two zeros, the step and the state.
fn nxp_answer(answer: &[u8]) -> Option<Option<Battery>> {
    let &[0x0e, 0x50, _, _, step, state, ..] = answer else { return None };
    // Critical, low, medium and high, with the percentages of ckb-next. 0 is a device that is off.
    let level = match step {
        1 => 15,
        2 => 30,
        3 => 50,
        4 => 100,
        _ => return Some(None),
    };
    let power = match state {
        2 => Power::Charging,
        3 => Power::Full,
        _ => Power::OnBattery,
    };
    Some(Some((level, power, Trust::Steps)))
}

// ---- Bragi

const GET: u8 = 0x02;
const LEVEL: u8 = 0x0f;
const CHARGE: u8 = 0x10;
const PRODUCT: u8 = 0x12;
const LINKED: u8 = 0x36;

struct Bragi {
    port: Box<dyn Port>,
    dialect: Dialect,
    /// It is a device on its own cable and not a receiver.
    plugged: bool,
}

impl Bragi {
    fn open(device: &HidDevice, dialect: Dialect, plugged: bool) -> Option<Bragi> {
        let port = device.open(Access::Talk, |c| dialect.fits(c))?;
        Some(Bragi { port, dialect, plugged })
    }

    /// Ask for a property of the device in a slot. Slot 0 is the receiver itself, or a device on its cable.
    fn get(&mut self, slot: u8, property: u8, plausible: impl Fn(u16) -> bool) -> Option<u16> {
        let dialect = self.dialect;
        let question = match dialect {
            Dialect::Numbered => vec![0x02, 8 | slot, GET, property],
            Dialect::V2(session) => vec![0, slot, 1, session, GET, property],
            _ => vec![0, 8 | slot, GET, property],
        };
        let answer = |report: &[u8]| {
            let (problem, value) = match (dialect, report) {
                (Dialect::Numbered, &[1, from, GET, status, low, high, ..]) if from == slot => (status, [low, high]),
                (Dialect::Plain, &[0, from, GET, status, low, high, ..]) if from == slot => (status, [low, high]),
                (Dialect::V2(ours), &[0, from, link, session, GET, status, low, high, ..]) if (from, session) == (slot, ours) => {
                    (link | status, [low, high])
                }
                _ => return None,
            };
            let value = u16::from_le_bytes(value);
            match problem {
                0 => plausible(value).then_some(Some(value)),
                _ => Some(None), // it says no: nobody there, or it does not have the property
            }
        };
        hid::ask(&mut *self.port, &question, ANSWER, answer).flatten()
    }

    /// Slots with something switched on, one bit for each from 1 to 7.
    fn linked(&mut self) -> Vec<u8> {
        match self.get(0, LINKED, |bits| bits & 0xff01 == 0) {
            Some(bits) => (1..=7).filter(|slot| bits >> slot & 1 == 1).collect(),
            None => vec![1], // it does not know, and nearly all of them have only one device
        }
    }

    fn battery(&mut self, slot: u8) -> Option<Battery> {
        // Below 1 % it may be the answer to a question for another property, or a device that is waking up.
        let tenths = |value: u16| (10..=1000).contains(&value);
        let mut level = match self.get(slot, LEVEL, tenths) {
            None if !self.plugged => self.get(slot, LEVEL, tenths)?, // the radio may have lost it
            first => first?,
        };
        for _ in 0..2 {
            // 800 DPI looks like 80 %. The same level twice in a row is not a coincidence.
            match self.get(slot, LEVEL, tenths) {
                Some(again) if again.abs_diff(level) > 10 => level = again,
                _ => return Some(gauge((level / 10) as u8, self.power(slot))),
            }
        }
        None
    }

    fn power(&mut self, slot: u8) -> Power {
        let known = |state: u16| (1..=3).contains(&state);
        let mut state = self.get(slot, CHARGE, known);
        if matches!(state, Some(1 | 3)) {
            // A muted microphone is a 1 too, when another program asks for it. Then the real one comes behind.
            state = self.get(slot, CHARGE, known).or(state);
        }
        match state {
            Some(1) => Power::Charging,
            Some(3) => Power::Full,
            None if self.plugged => Power::Charging,
            _ => Power::OnBattery, // the ones with AA cells do not have this property
        }
    }

    /// Product number of the device in a slot. The number of the brand is another property.
    fn product(&mut self, slot: u8) -> Option<u16> {
        self.get(slot, PRODUCT, |number| number != CORSAIR && matches!(number >> 8, 0x0a | 0x1b | 0x2a | 0x2b))
    }
}

/// A device on its cable answers for itself, except the Virtuoso SE, which still wants a slot.
fn on_cable(device: &HidDevice, dialect: Dialect) -> Option<Battery> {
    if dialect == Dialect::Nxp {
        return nxp(device);
    }
    let mut bragi = Bragi::open(device, dialect, true)?;
    match bragi.battery(0) {
        None if dialect == Dialect::Numbered => bragi.battery(1),
        answer => answer,
    }
}

/// What has answered behind each receiver since the program started. A receiver forgets a device
/// that goes to sleep, and this is how it keeps its place on the panel.
static SEEN: Mutex<Vec<(u32, u16)>> = Mutex::new(Vec::new());

/// All the devices of a receiver. `own` is the one that came in the same box.
fn behind(device: &HidDevice, dialect: Dialect, own: Option<&'static Device>) -> Vec<Reading> {
    let mut found: Vec<(u16, Option<Battery>)> = Vec::new();
    if let Some(mut bragi) = Bragi::open(device, dialect, false) {
        let start = Instant::now();
        for slot in bragi.linked() {
            if start.elapsed() > ANSWER * 3 {
                break;
            }
            let Some(battery) = bragi.battery(slot) else { continue };
            // Slot 1 of a headset receiver is the headset. In the others anything can be paired.
            let product = if slot == 1 && dialect == Dialect::Numbered { None } else { bragi.product(slot) };
            let model = product.and_then(owner).or(own.filter(|_| slot == 1));
            if let Some(product) = model.map(Device::identity).or(product) {
                found.push((product, Some(battery)));
            }
        }
    }
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    for (product, _) in &found {
        if !seen.contains(&(device.place, *product)) {
            seen.push((device.place, *product));
        }
    }
    let mut expected: Vec<u16> = seen.iter().filter(|(place, _)| *place == device.place).map(|(_, product)| *product).collect();
    // The mouse of the box may have been replaced by another one, a headset not.
    if expected.is_empty() || dialect == Dialect::Numbered {
        expected.extend(own.map(Device::identity));
    }
    for product in expected {
        if !found.iter().any(|(id, _)| *id == product) {
            found.push((product, None));
        }
    }
    found.into_iter().map(|(product, battery)| reading(product, battery)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*};

    const VOID: Caps = Caps { page: 0xffc5, usage: 1, input: 5, output: 20, feature: 0 };
    const NXP: Caps = Caps { page: 0xffc2, usage: 4, input: 65, output: 65, feature: 65 };
    const NXP_NEWS: Caps = Caps { page: 0xffc2, usage: 3, input: 64, output: 0, feature: 0 };
    const NUMBERED: Caps = Caps { page: 0xff42, usage: 1, input: 64, output: 64, feature: 0 };
    const NUMBERED_NEWS: Caps = Caps { page: 0xff42, usage: 2, input: 64, output: 0, feature: 0 };
    const PLAIN: Caps = Caps { page: 0xff42, usage: 1, input: 65, output: 65, feature: 0 };
    const PLAIN_NEWS: Caps = Caps { page: 0xff42, usage: 2, input: 65, output: 0, feature: 0 };

    fn ask(question: &[u8]) -> Step {
        Write(question.to_vec())
    }

    fn say(answer: &[u8]) -> Step {
        Input(answer.to_vec())
    }

    /// Each test has its receivers in another place, because what was seen behind them is remembered.
    fn receiver(product: u16, place: u32, all: &[Caps], steps: &[Step]) -> HidDevice {
        let mut device = fake::device_with(CORSAIR, product, all, steps);
        device.place = place;
        assert!(supports(&device));
        device
    }

    fn cable(product: u16, all: &[Caps], steps: &[Step]) -> Reading {
        let device = fake::device_with(CORSAIR, product, all, steps);
        assert!(supports(&device));
        let mut readings = read(&device);
        assert_eq!(device.fake.unwrap().left(), 0);
        assert_eq!(readings.len(), 1);
        readings.remove(0)
    }

    /// Reads and makes sure that the whole script was used.
    fn finish(device: HidDevice) -> Vec<Reading> {
        let readings = read(&device);
        assert_eq!(device.fake.unwrap().left(), 0);
        readings
    }

    fn shown(reading: &Reading) -> (&str, Option<u8>, Power, Trust) {
        (&reading.name, reading.level, reading.power, reading.trust)
    }

    /// Real answer of a VOID ELITE at 22 % (HaloBattery, pull request 768).
    #[test]
    fn void_headset() {
        let steps = [ask(&[0xc9, 0x64]), say(&[0x65, 0, 0, 0, 0]), say(&[0x64, 0x00, 0x16, 0xb1, 0x01])];
        let device = receiver(0x0a51, 0, &[Caps { page: 0xff00, ..VOID }, VOID], &steps);
        let readings = finish(device);
        assert_eq!(shown(&readings[0]), ("Corsair VOID RGB ELITE Wireless", Some(22), Power::OnBattery, Trust::Exact));
        assert_eq!((readings.len(), readings[0].wired), (1, false));
    }

    #[test]
    fn void_states() {
        let decode = |level, radio, state| void_answer(&[0x64, 0, level, radio, state]).unwrap();
        assert_eq!(decode(0x80 | 60, 177, 1), Some((60, Power::OnBattery, Trust::Exact))); // microphone up
        assert_eq!(decode(12, 177, 2), Some((12, Power::OnBattery, Trust::Exact)));
        assert_eq!(decode(3, 177, 3), Some((3, Power::OnBattery, Trust::Exact)));
        assert_eq!(decode(100, 177, 4), Some((100, Power::Full, Trust::Exact)));
        assert_eq!(decode(100, 177, 5), Some((99, Power::Charging, Trust::Voltage)));
        assert_eq!(decode(70, 177, 4), Some((70, Power::Charging, Trust::Voltage)));
        assert_eq!(decode(127, 177, 1), Some((100, Power::OnBattery, Trust::Exact)));
        for (radio, state) in [(177, 0), (177, 6), (51, 0), (51, 1), (52, 1), (49, 1), (38, 1)] {
            assert_eq!(decode(50, radio, state), None);
        }
        for other in [&[0x64, 0, 50, 177][..], &[0x66, 0, 50, 177, 1], &[]] {
            assert_eq!(void_answer(other), None);
        }
    }

    #[test]
    fn a_void_that_is_off_or_silent_has_no_level() {
        for answer in [
            vec![ask(&[0xc9, 0x64]), say(&[0x64, 0, 0, 0x33, 0])],
            vec![ask(&[0xc9, 0x64]), Silence, ask(&[0xc9, 0x64]), Silence],
        ] {
            let readings = finish(receiver(0x0a55, 0, &[VOID], &answer));
            assert_eq!((readings.len(), readings[0].level, readings[0].certain), (1, None, true));
        }
    }

    /// Real answers of an HS80 MAX on Windows 11 with iCUE open (hs80-battery-widget, RESULTS.md). The ones for iCUE in
    /// between are made up, except the product number: all of them look like a level in some way.
    #[test]
    fn headset_next_to_icue() {
        let steps = [
            ask(&[0x02, 0x08, 0x02, 0x36]),
            Silence,
            ask(&[0x02, 0x09, 0x02, 0x0f]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x96, 0x0a]), // product number
            say(&[0x01, 0x00, 0x02, 0x00, 0xf4, 0x01]), // the receiver, not the headset
            say(&[0x01, 0x01, 0x06, 0x00, 0xf4, 0x01]), // another command
            say(&[0x03, 0x01, 0x02, 0x00, 0xf4, 0x01]), // another report
            say(&[0x01, 0x01, 0x02]),                   // too short, the rest is filled with zeros
            say(&[0x01, 0x01, 0x02, 0x00, 0xc2, 0x01]),
            ask(&[0x02, 0x09, 0x02, 0x0f]),
            say(&[0x01, 0x01, 0x02, 0x00, 0xc2, 0x01]),
            ask(&[0x02, 0x09, 0x02, 0x10]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x02]),
        ];
        let readings = finish(receiver(0x0a97, 1, &[NUMBERED_NEWS, NUMBERED], &steps));
        assert_eq!(readings.len(), 1);
        assert_eq!(shown(&readings[0]), ("Corsair HS80 MAX Wireless", Some(45), Power::OnBattery, Trust::Exact));
        assert_eq!((readings[0].id.as_str(), readings[0].wired), ("1b1c:0a96", false));
    }

    /// The whole conversation is real: a Virtuoso at 42 % that charges, with iCUE open
    /// (Wireless-Device-Battery-Monitor by ferloom, pull request 994).
    #[test]
    fn headset_that_charges() {
        let steps = [
            ask(&[0x02, 0x08, 0x02, 0x36]),
            say(&[0x01, 0x00, 0x02, 0x00, 0x02, 0x00, 0x00, 0x00]),
            ask(&[0x02, 0x09, 0x02, 0x0f]),
            say(&[0x01, 0x01, 0x02, 0x00, 0xa4, 0x01, 0x00, 0x00]),
            ask(&[0x02, 0x09, 0x02, 0x0f]),
            say(&[0x01, 0x01, 0x02, 0x00, 0xa4, 0x01, 0x00, 0x00]),
            ask(&[0x02, 0x09, 0x02, 0x10]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00]),
            ask(&[0x02, 0x09, 0x02, 0x10]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00]),
        ];
        let readings = finish(receiver(0x0a42, 2, &[Caps { feature: 64, ..NUMBERED }], &steps));
        assert_eq!(readings.len(), 1);
        assert_eq!(shown(&readings[0]), ("Corsair Virtuoso RGB Wireless", Some(42), Power::Charging, Trust::Voltage));
        assert_eq!(readings[0].id, "1b1c:0a41");
    }

    /// With its microphone muted, and a program that asks for that all the time (HeadsetControl, pull request 667).
    #[test]
    fn headset_with_a_muted_microphone() {
        let steps = [
            ask(&[0x02, 0x08, 0x02, 0x36]),
            say(&[0x01, 0x00, 0x02, 0x00, 0x02]),
            ask(&[0x02, 0x09, 0x02, 0x0f]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x01]),
            say(&[0x01, 0x01, 0x02, 0x00, 0xc2, 0x01]),
            ask(&[0x02, 0x09, 0x02, 0x0f]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x01]),
            say(&[0x01, 0x01, 0x02, 0x00, 0xc2, 0x01]),
            ask(&[0x02, 0x09, 0x02, 0x10]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x01]),
            ask(&[0x02, 0x09, 0x02, 0x10]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x02]),
        ];
        let readings = finish(receiver(0x0a97, 12, &[NUMBERED], &steps));
        assert_eq!(shown(&readings[0]), ("Corsair HS80 MAX Wireless", Some(45), Power::OnBattery, Trust::Exact));
    }

    /// On its cable this one refuses to answer for itself and wants to be asked as if it were behind a receiver
    /// (HeadsetControl). The level is the one of a real SE on its receiver (HaloBattery, issue 204).
    #[test]
    fn virtuoso_se_on_its_cable() {
        let reading = cable(
            0x0a3d,
            &[NUMBERED],
            &[
                ask(&[0x02, 0x08, 0x02, 0x0f]),
                say(&[0x01, 0x00, 0x02, 0x09]),
                ask(&[0x02, 0x09, 0x02, 0x0f]),
                say(&[0x01, 0x01, 0x02, 0x00, 0xc0, 0x03]),
                ask(&[0x02, 0x09, 0x02, 0x0f]),
                say(&[0x01, 0x01, 0x02, 0x00, 0xc0, 0x03]),
                ask(&[0x02, 0x09, 0x02, 0x10]),
                say(&[0x01, 0x01, 0x02, 0x00, 0x03]),
                ask(&[0x02, 0x09, 0x02, 0x10]),
                say(&[0x01, 0x01, 0x02, 0x00, 0x03]),
            ],
        );
        assert_eq!(shown(&reading), ("Corsair Virtuoso RGB Wireless SE", Some(96), Power::Full, Trust::Exact));
        assert!(reading.wired);
    }

    /// A receiver for many models with an M75 Wireless. The slots and the product number are real answers (PeriHub,
    /// issue 519). That report only says that the level was 41 %.
    #[test]
    fn mouse_that_goes_to_sleep() {
        let slots = ask(&[0x00, 0x08, 0x02, 0x36]);
        let nobody = say(&[0x00, 0x00, 0x02, 0x00, 0x00, 0x00]);
        // Nothing is known yet.
        assert_eq!(finish(receiver(0x1bdc, 3, &[PLAIN], &[slots.clone(), nobody.clone()])), []);
        let steps = [
            slots.clone(),
            say(&[0x00, 0x00, 0x02, 0x00, 0x02, 0x00, 0x00, 0x00, 0x1b, 0x00, 0x00, 0xf1, 0x1b, 0x02, 0x10]),
            ask(&[0x00, 0x09, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x02, 0x00, 0x9a, 0x01]),
            ask(&[0x00, 0x09, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x02, 0x00, 0x9a, 0x01]),
            ask(&[0x00, 0x09, 0x02, 0x10]),
            say(&[0x00, 0x01, 0x02, 0x00, 0x02]),
            ask(&[0x00, 0x09, 0x02, 0x12]),
            say(&[0x00, 0x01, 0x02, 0x00, 0x1c, 0x1b]), // the number of the brand, for another program
            say(&[0x00, 0x01, 0x02, 0x00, 0xf1, 0x1b]),
        ];
        let awake = finish(receiver(0x1bdc, 3, &[PLAIN_NEWS, PLAIN], &steps));
        assert_eq!(awake.len(), 1);
        assert_eq!(shown(&awake[0]), ("Corsair M75 Wireless", Some(41), Power::OnBattery, Trust::Exact));
        let asleep = finish(receiver(0x1bdc, 3, &[PLAIN], &[slots, nobody]));
        assert_eq!(asleep.len(), 1);
        assert_eq!((asleep[0].id.as_str(), asleep[0].level), ("1b1c:1bf1", None));
        assert_eq!(asleep[0].id, awake[0].id);
    }

    /// Two devices on the receiver of an HS80, with the levels of a real one: 31.0 and 61.0 % (pull request 611, also by
    /// ferloom).
    #[test]
    fn headset_and_mouse_on_one_receiver() {
        let steps = [
            ask(&[0x02, 0x08, 0x02, 0x36]),
            say(&[0x01, 0x00, 0x02, 0x00, 0x06, 0x00]),
            ask(&[0x02, 0x09, 0x02, 0x0f]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x36, 0x01]),
            ask(&[0x02, 0x09, 0x02, 0x0f]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x36, 0x01]),
            ask(&[0x02, 0x09, 0x02, 0x10]),
            say(&[0x01, 0x01, 0x02, 0x00, 0x02]),
            ask(&[0x02, 0x0a, 0x02, 0x0f]),
            say(&[0x01, 0x02, 0x02, 0x00, 0x62, 0x02]),
            ask(&[0x02, 0x0a, 0x02, 0x0f]),
            say(&[0x01, 0x02, 0x02, 0x00, 0x62, 0x02]),
            ask(&[0x02, 0x0a, 0x02, 0x10]),
            say(&[0x01, 0x02, 0x02, 0x00, 0x02]),
            ask(&[0x02, 0x0a, 0x02, 0x12]),
            say(&[0x01, 0x02, 0x02, 0x00, 0x5e, 0x1b]),
        ];
        let readings = finish(receiver(0x0a6b, 4, &[NUMBERED], &steps));
        let levels: Vec<_> = readings.iter().map(|r| (r.name.as_str(), r.kind, r.level)).collect();
        assert_eq!(
            levels,
            [("Corsair HS80 RGB Wireless", Kind::Headset, Some(31)), ("Corsair Harpoon RGB Wireless", Kind::Mouse, Some(61)),]
        );
    }

    /// The box says Dark Core, but the owner paired an M65 (its level is real: HaloBattery, issue 411). Before it
    /// answers nobody can know.
    #[test]
    fn another_mouse_on_a_receiver() {
        let silence = [
            ask(&[0x00, 0x08, 0x02, 0x36]),
            Silence,
            ask(&[0x00, 0x09, 0x02, 0x0f]),
            Silence,
            ask(&[0x00, 0x09, 0x02, 0x0f]),
            Silence,
        ];
        let before = finish(receiver(0x1b7f, 5, &[PLAIN], &silence));
        assert_eq!((before.len(), shown(&before[0]).0, before[0].level), (1, "Corsair Dark Core RGB PRO SE", None));
        let steps = [
            ask(&[0x00, 0x08, 0x02, 0x36]),
            say(&[0x00, 0x00, 0x02, 0x05]),
            ask(&[0x00, 0x09, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x02, 0x00, 0xd4, 0x03]),
            ask(&[0x00, 0x09, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x02, 0x00, 0xd4, 0x03]),
            ask(&[0x00, 0x09, 0x02, 0x10]),
            say(&[0x00, 0x01, 0x02, 0x00, 0x02]),
            ask(&[0x00, 0x09, 0x02, 0x12]),
            say(&[0x00, 0x01, 0x02, 0x00, 0xb5, 0x1b]),
        ];
        let after = finish(receiver(0x1b7f, 5, &[PLAIN], &steps));
        assert_eq!(after.len(), 1);
        assert_eq!(shown(&after[0]), ("Corsair M65 RGB Ultra Wireless", Some(98), Power::OnBattery, Trust::Exact));
        assert_eq!(shown(&finish(receiver(0x1b7f, 5, &[PLAIN], &silence))[0]).0, "Corsair M65 RGB Ultra Wireless");
    }

    /// The Katar PRO has AA cells, so it does not know about charging, and nobody has published its product number.
    #[test]
    fn mouse_with_aa_cells() {
        let steps = [
            ask(&[0x00, 0x08, 0x02, 0x36]),
            say(&[0x00, 0x00, 0x02, 0x00, 0x02]),
            ask(&[0x00, 0x09, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x02, 0x00, 0x26, 0x02]),
            ask(&[0x00, 0x09, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x02, 0x00, 0x26, 0x02]),
            ask(&[0x00, 0x09, 0x02, 0x10]),
            say(&[0x00, 0x01, 0x02, 0x05]),
            ask(&[0x00, 0x09, 0x02, 0x12]),
            say(&[0x00, 0x01, 0x02, 0x00, 0x94, 0x1b]),
        ];
        let readings = finish(receiver(0x1b94, 11, &[PLAIN], &steps));
        assert_eq!(readings.len(), 1);
        assert_eq!(shown(&readings[0]), ("Corsair Katar PRO Wireless", Some(55), Power::OnBattery, Trust::Exact));
    }

    /// A model that is newer than this table still has a level.
    #[test]
    fn unknown_mouse() {
        let steps = [
            ask(&[0x00, 0x08, 0x02, 0x36]),
            say(&[0x00, 0x00, 0x02, 0x00, 0x04]),
            ask(&[0x00, 0x0a, 0x02, 0x0f]),
            say(&[0x00, 0x02, 0x02, 0x00, 0x0a, 0x00]),
            ask(&[0x00, 0x0a, 0x02, 0x0f]),
            Silence,
            ask(&[0x00, 0x0a, 0x02, 0x10]),
            Silence,
            ask(&[0x00, 0x0a, 0x02, 0x12]),
            say(&[0x00, 0x02, 0x02, 0x00, 0xff, 0x2b]),
        ];
        let readings = finish(receiver(0x2b00, 6, &[PLAIN], &steps));
        assert_eq!(shown(&readings[0]), ("Corsair wireless device", Some(1), Power::OnBattery, Trust::Exact));
        assert_eq!(readings[0].id, "1b1c:2bff");
    }

    /// Real level and charge of a Sabre v3 PRO at 66 % (issue 4498 of Wireless-Device-Battery-Monitor by krisgfx9), with
    /// frames that iCUE caused in its own sessions (battery-hub, issue 249).
    #[test]
    fn slipstream_v2_receiver() {
        let steps = [
            ask(&[0x00, 0x00, 0x01, 0x01, 0x02, 0x36]),
            say(&[0x00, 0x00, 0x00, 0x01, 0x02, 0x03]),
            ask(&[0x00, 0x01, 0x01, 0x01, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x00, 0x02, 0x02, 0x00, 0x3f, 0x2b]),
            say(&[0x00, 0x00, 0x00, 0x03, 0x01, 0x00]),
            say(&[0x00, 0x01, 0x00, 0x02, 0x02, 0x00, 0x20, 0x03]), // made up: 800 in the session of iCUE
            say(&[0x00, 0x01, 0x00, 0x01, 0x02, 0x00, 0x94, 0x02]),
            ask(&[0x00, 0x01, 0x01, 0x01, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x00, 0x01, 0x02, 0x00, 0x94, 0x02]),
            ask(&[0x00, 0x01, 0x01, 0x01, 0x02, 0x10]),
            say(&[0x00, 0x01, 0x00, 0x01, 0x02, 0x00, 0x02]),
            ask(&[0x00, 0x01, 0x01, 0x01, 0x02, 0x12]),
            say(&[0x00, 0x01, 0x00, 0x01, 0x02, 0x00, 0x3f, 0x2b]),
        ];
        let readings = finish(receiver(0x2b42, 7, &[PLAIN_NEWS, PLAIN], &steps));
        assert_eq!(readings.len(), 1);
        assert_eq!(shown(&readings[0]), ("Corsair Sabre v3 PRO", Some(66), Power::OnBattery, Trust::Exact));
        assert_eq!(readings[0].id, "1b1c:2b43");
    }

    /// Real answer of a keyboard whose radio has no session open (HaloBattery, issue 729). The second one is made up: the
    /// remains of a level do not count either.
    #[test]
    fn slipstream_v2_without_session() {
        let steps = [
            ask(&[0x00, 0x00, 0x01, 0x01, 0x02, 0x36]),
            say(&[0x00, 0x00, 0x00, 0x01, 0x02, 0x03]),
            ask(&[0x00, 0x01, 0x01, 0x01, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x0f, 0x01, 0x02, 0x00, 0x00, 0x00]),
            ask(&[0x00, 0x01, 0x01, 0x01, 0x02, 0x0f]),
            say(&[0x00, 0x01, 0x0f, 0x01, 0x02, 0x00, 0xb4, 0x00]),
        ];
        assert_eq!(finish(receiver(0x2b1b, 8, &[PLAIN], &steps)), []);
    }

    /// Real answers (HaloBattery, issue 543 and pull request 860).
    #[test]
    fn slipstream_v2_on_its_cable() {
        // Sabre v3 PRO: 97 % and charging.
        let mouse = cable(
            0x2b43,
            &[PLAIN],
            &[
                ask(&[0x00, 0x00, 0x01, 0x01, 0x02, 0x0f]),
                say(&[0x00, 0x00, 0x00, 0x01, 0x02, 0x00, 0xca, 0x03]),
                ask(&[0x00, 0x00, 0x01, 0x01, 0x02, 0x0f]),
                say(&[0x00, 0x00, 0x00, 0x01, 0x02, 0x00, 0xca, 0x03]),
                ask(&[0x00, 0x00, 0x01, 0x01, 0x02, 0x10]),
                say(&[0x00, 0x00, 0x00, 0x01, 0x02, 0x00, 0x01]),
                ask(&[0x00, 0x00, 0x01, 0x01, 0x02, 0x10]),
                say(&[0x00, 0x00, 0x00, 0x01, 0x02, 0x00, 0x01]),
            ],
        );
        assert_eq!(shown(&mouse), ("Corsair Sabre v3 PRO", Some(97), Power::Charging, Trust::Voltage));
        assert_eq!((mouse.id.as_str(), mouse.wired), ("1b1c:2b43", true));
        // Vanguard 96: 100 % and still charging, in session 0 and with longer reports.
        let keyboard = cable(
            0x2b0f,
            &[Caps { input: 1025, output: 1025, ..PLAIN }],
            &[
                ask(&[0x00, 0x00, 0x01, 0x00, 0x02, 0x0f]),
                say(&[0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0xe8, 0x03]),
                ask(&[0x00, 0x00, 0x01, 0x00, 0x02, 0x0f]),
                say(&[0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0xe8, 0x03]),
                ask(&[0x00, 0x00, 0x01, 0x00, 0x02, 0x10]),
                say(&[0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01]),
                ask(&[0x00, 0x00, 0x01, 0x00, 0x02, 0x10]),
                Silence,
            ],
        );
        assert_eq!(shown(&keyboard), ("Corsair Vanguard 96 Wireless", Some(99), Power::Charging, Trust::Voltage));
    }

    /// Real answers of an M65 on its cable: 83 % and charging, and later full (HaloBattery, issue 411).
    #[test]
    fn mouse_on_its_cable() {
        let talk = |level: [u8; 2], state: Option<u8>| {
            let level = [ask(&[0x00, 0x08, 0x02, 0x0f]), say(&[0x00, 0x00, 0x02, 0x00, level[0], level[1]])];
            let ask_state = ask(&[0x00, 0x08, 0x02, 0x10]);
            let state = match state.map(|state| say(&[0x00, 0x00, 0x02, 0x00, state])) {
                Some(state) => vec![ask_state.clone(), state.clone(), ask_state, state],
                None => vec![ask_state, Silence],
            };
            cable(0x1bb5, &[PLAIN_NEWS, PLAIN], &[level.to_vec(), level.to_vec(), state].concat())
        };
        let charging = talk([0x3e, 0x03], Some(1));
        assert_eq!(shown(&charging), ("Corsair M65 RGB Ultra Wireless", Some(83), Power::Charging, Trust::Voltage));
        assert_eq!((charging.id.as_str(), charging.wired), ("1b1c:1bb5", true));
        assert_eq!(shown(&talk([0xe8, 0x03], Some(3))).1, Some(100));
        assert_eq!(talk([0xe8, 0x03], Some(3)).power, Power::Full);
        // An Ironclaw says 100 % on its cable from the first minute: it is not full yet.
        assert_eq!(talk([0xe8, 0x03], Some(1)).level, Some(99));
        assert_eq!(talk([0x3e, 0x03], None).power, Power::Charging);
        // Nobody answers: one question and no more, because there is no radio.
        assert_eq!(cable(0x1bb5, &[PLAIN], &[ask(&[0x00, 0x08, 0x02, 0x0f]), Silence]).level, None);
    }

    #[test]
    fn levels_must_agree() {
        let question = ask(&[0x00, 0x08, 0x02, 0x0f]);
        let level = |tenths: u16| say(&[0x00, 0x00, 0x02, 0x00, tenths.to_le_bytes()[0], tenths.to_le_bytes()[1]]);
        // 800 DPI for another program, and then the level twice.
        let script = [
            question.clone(),
            level(800),
            question.clone(),
            level(305),
            question.clone(),
            level(304),
            ask(&[0x00, 0x08, 0x02, 0x10]),
            Silence,
        ];
        assert_eq!(cable(0x1bb5, &[PLAIN], &script).level, Some(30));
        let script = [question.clone(), level(800), question.clone(), level(305), question.clone(), level(500)];
        assert_eq!(cable(0x1bb5, &[PLAIN], &script).level, None);
        // Values that are not a level.
        let script = [question, level(0), level(3), level(1001), level(0xffff)];
        assert_eq!(cable(0x1bb5, &[PLAIN], &script).level, None);
    }

    /// Real answers: a Dark Core RGB SE through a feature report (OpenLinkHub), and a K63 through the other interface
    /// on Windows (battery-hub, issue 387).
    #[test]
    fn devices_with_four_steps() {
        let question = SetFeature(vec![0x00, 0x0e, 0x50]);
        let steps =
            [question.clone(), Feature(vec![0x00, 0x0e, 0x51, 0, 0, 0x02]), Feature(vec![0x00, 0x0e, 0x50, 0, 0, 0x04, 0x01])];
        let readings = finish(receiver(0x1b51, 0, &[NXP_NEWS, NXP], &steps));
        assert_eq!(shown(&readings[0]), ("Corsair Dark Core RGB SE", Some(100), Power::OnBattery, Trust::Steps));

        let steps = [
            question.clone(),
            Silence,
            ask(&[0x00, 0x0e, 0x50]),
            say(&[0x0e, 0x51, 0, 0, 0x02]),
            say(&[0x0e, 0x50, 0, 0, 0x03, 0x01]),
        ];
        let readings = finish(receiver(0x1b50, 0, &[NXP_NEWS, NXP], &steps));
        assert_eq!(shown(&readings[0]), ("Corsair K63 Wireless", Some(50), Power::OnBattery, Trust::Steps));

        let off = [question.clone(), Feature(vec![0x00, 0x0e, 0x50, 0, 0, 0x00, 0x01])];
        assert_eq!(finish(receiver(0x1b64, 0, &[NXP], &off))[0].level, None);
        let silent = [question.clone(), Silence, Silence, Silence];
        assert_eq!(finish(receiver(0x1b8f, 0, &[NXP], &silent))[0].level, None);

        let reading = cable(0x1b8c, &[NXP], &[question, Feature(vec![0x00, 0x0e, 0x50, 0, 0, 0x01, 0x02])]);
        assert_eq!(shown(&reading), ("Corsair K63 Wireless", Some(15), Power::Charging, Trust::Steps));
        assert_eq!((reading.id.as_str(), reading.wired), ("1b1c:1b45", true));
    }

    #[test]
    fn every_product_is_in_one_place() {
        let mut all: Vec<u16> = DEVICES.iter().flat_map(|d| d.own.iter().chain(d.receivers)).copied().collect();
        all.extend(HUBS.iter().map(|(product, _)| *product));
        let total = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), total);
        assert!(UNSURE.iter().all(|product| DEVICES.iter().any(|d| d.identity() == *product)));
        for device in DEVICES {
            assert!(device.name.starts_with("Corsair ") && device.identity() != 0, "{}", device.name);
        }
    }

    #[test]
    fn only_wireless_products_and_their_own_collection() {
        let every = [VOID, NXP, NXP_NEWS, NUMBERED, NUMBERED_NEWS, PLAIN, PLAIN_NEWS];
        let is = |product, caps: &[Caps]| supports(&fake::device_with(CORSAIR, product, caps, &[]));
        for other in [
            0x0a0f, 0x1b1c, 0x1b29, 0x1b2a, 0x0a17, 0x0a1d, 0x0a52, 0x0a56, 0x0a88, // wired: VOID and HS80
            0x1b5c, 0x1b5d, 0x1b75, 0x1b70, 0x1b79, 0x1b93, 0x1b9e, 0x1bac, 0x1be3, 0x1bf0, // wired mice
            0x1b7c, 0x1b89, 0x1ba0, 0x1bb3, 0x1bc4, 0x1bc7, 0x1bd4, 0x2b01, 0x2b0c, 0x2b0d, 0x2b0e, // wired keyboards
            0x1b9b, 0x0c3f, // mouse mat and fan controller
            0x2a13, 0x3a05, 0x3a08, 0x3a41, 0x2b2a, 0x2b34, 0x2b28, // other protocols: HS35 v3, SCUF, Sabre v2 PRO
        ] {
            assert!(!is(other, &every), "{other:04x}");
        }
        assert!(is(0x0a55, &[VOID]) && !is(0x0a55, &[NUMBERED, PLAIN]));
        assert!(is(0x1b50, &[NXP]) && !is(0x1b50, &[NXP_NEWS, PLAIN]));
        assert!(is(0x2a08, &[NUMBERED]) && !is(0x2a08, &[NUMBERED_NEWS, PLAIN]));
        assert!(is(0x1bdc, &[PLAIN]) && !is(0x1bdc, &[PLAIN_NEWS, NUMBERED]));
        assert!(is(0x2b04, &[Caps { input: 513, output: 513, ..PLAIN }]));
        for (product, caps) in [(0x0a55, VOID), (0x1b50, NXP), (0x2a08, NUMBERED), (0x1bdc, PLAIN), (0x2b42, PLAIN)] {
            assert!(!is(product, &[Caps { usage: 7, ..caps }, Caps { page: 0xff00, ..caps }]), "{product:04x}");
        }
        let mut device = fake::device(CORSAIR, 0x0a64, NUMBERED, &[]);
        assert!(supports(&device));
        device.bus = Bus::Bluetooth;
        assert!(!supports(&device));
        device = fake::device(0x046d, 0x0a64, NUMBERED, &[]);
        assert!(!supports(&device));
    }

    #[test]
    fn models_without_proof_wait_for_a_level() {
        let off = [ask(&[0x02, 0x08, 0x02, 0x36]), say(&[0x01, 0x00, 0x02, 0x00, 0x00])];
        assert!(!finish(receiver(0x0a92, 9, &[NUMBERED], &off))[0].certain);
        assert!(finish(receiver(0x0a8f, 10, &[NUMBERED], &off))[0].certain);
    }
}
