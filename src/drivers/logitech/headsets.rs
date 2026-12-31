//! Logitech and ASTRO headsets that do not speak HID++. The G930 reports a raw value.
//!
//! - The newer Logitech ones ("Centurion"). A message is `[feature, function << 4 | mark, data..]`
//!   and the answer repeats the first two bytes. It travels in reports of 64 bytes, as
//!   `51 (length + 1) 00 message` or `50 23 (length + 1) 00 message`. The receiver has a feature
//!   that passes messages on to the headset, the bridge: `[bridge, 10 | mark, 00, length, 00,
//!   message]`, and the answer of the headset comes in `[bridge, 10, .., .., 00, answer]`. Feature 00
//!   says where the others are: 0003 is the bridge and 0104 the battery, whose function 0 gives
//!   `[percentage, the same in tens, state]`.
//!   Sources: Solaar (https://github.com/pwr-Solaar/Solaar, its centurion.py), HeadsetControl
//!   (https://github.com/Sapd/HeadsetControl, logitech_centurion_protocol.hpp) and Battery Hub
//!   (https://github.com/battery-hub/battery-hub, table.js). Owners have tried it on a PRO X 2, a
//!   PRO X3, a G522, a G325 and an A20 X.
//! - G735: the same messages inside reports F2 of 271 bytes, without a bridge. From a capture of G HUB in
//!   https://github.com/krisgfx9/Wireless-Device-Battery-Monitor (logitech_g735.cpp).
//! - G321: feature report `24 2b 00`, and the answer is an input report. From
//!   https://github.com/gleyssonsc/g321-studio, tried by an owner in ferloom's battery monitor (#107).
//! - ASTRO A50 X and A50 of 2024 (Gen 5): HeadsetControl, logitech_astro_a50.hpp.
//! - ASTRO A50 of 2019 (Gen 4): HeadsetControl, logitech_astro_a50_gen4.hpp, and
//!   https://github.com/tdryer/eh-fifty. Its answers do not say what they answer.

use crate::drivers::{id, id_of};
use crate::hid::{self, Access, Caps, HidDevice, Port};
use crate::model::{Kind, Power, Reading, Trust};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub struct Headset {
    vendor: u16,
    product: u16,
    name: &'static str,
    language: Language,
}

/// How a headset is asked.
#[derive(Clone, Copy)]
enum Language {
    /// Centurion through a receiver, with the first bytes of its reports.
    Receiver(&'static [u8]),
    /// Centurion with the headset itself, on its cable. The number is the product of its receiver.
    Cable(u16),
    /// Centurion inside long reports.
    Wrapped,
    G321,
    G930,
    A30,
    A50,
    A50Gen3,
    A50Gen4,
}
use Language::*;

/// First bytes of the reports of the PRO X 2, and of all that came later.
const PRO_X_2: &[u8] = &[0x51];
const LATER: &[u8] = &[0x50, 0x23];

const HEADSETS: &[Headset] = &[
    Headset { vendor: 0x046d, product: 0x0a1f, name: "Logitech G930", language: G930 },
    Headset { vendor: 0x046d, product: 0x0af7, name: "Logitech PRO X 2 LIGHTSPEED", language: Receiver(PRO_X_2) },
    Headset { vendor: 0x046d, product: 0x0b45, name: "Logitech PRO X3 LIGHTSPEED", language: Receiver(LATER) },
    Headset { vendor: 0x046d, product: 0x0b18, name: "Logitech G522 LIGHTSPEED", language: Receiver(LATER) },
    Headset { vendor: 0x046d, product: 0x0b19, name: "Logitech G522 LIGHTSPEED", language: Cable(0x0b18) },
    Headset { vendor: 0x046d, product: 0x0b21, name: "Logitech G325 LIGHTSPEED", language: Receiver(LATER) },
    Headset { vendor: 0x046d, product: 0x0b35, name: "ASTRO A20 X", language: Receiver(LATER) },
    Headset { vendor: 0x046d, product: 0x0b2e, name: "ASTRO A20 X", language: Cable(0x0b35) },
    Headset { vendor: 0x046d, product: 0x0ad8, name: "Logitech G735", language: Wrapped },
    Headset { vendor: 0x046d, product: 0x0b39, name: "Logitech G321 LIGHTSPEED", language: G321 },
    Headset { vendor: 0x046d, product: 0x0b0b, name: "ASTRO A50 X", language: A50 },
    Headset { vendor: 0x046d, product: 0x0b1c, name: "ASTRO A50 (Gen 5)", language: A50 },
    Headset { vendor: 0x9886, product: 0x0050, name: "ASTRO A30", language: A30 },
    Headset { vendor: 0x9886, product: 0x0062, name: "ASTRO A30", language: A30 },
    Headset { vendor: 0x9886, product: 0x004f, name: "ASTRO A30", language: A30 },
    Headset { vendor: 0x9886, product: 0x0015, name: "ASTRO A50 (Gen 3)", language: A50Gen3 },
    Headset { vendor: 0x9886, product: 0x002c, name: "ASTRO A50 (Gen 4)", language: A50Gen4 },
];

impl Language {
    /// The only collection where these questions belong.
    fn place(self) -> Caps {
        match self {
            Receiver(_) | Cable(_) => Caps { page: 0xffa0, usage: 0x0001, input: 64, output: 64, feature: 0 },
            Wrapped => Caps { page: 0xff03, usage: 0x0001, input: 271, output: 271, feature: 0 },
            G930 => Caps { page: 0xff00, usage: 1, input: 5, output: 0, feature: 64 },
            G321 => Caps { page: 0xff00, usage: 0x0212, input: 61, output: 61, feature: 67 },
            A30 => Caps { page: 0xff03, usage: 1, input: 64, output: 0, feature: 0 },
            A50 | A50Gen3 | A50Gen4 => Caps { page: 0xff32, usage: 0x0074, input: 64, output: 64, feature: 0 },
        }
    }

    /// Some of these collections also have a feature report, which only matters where it is used.
    fn belongs(self, caps: Caps) -> bool {
        let place = self.place();
        if matches!(self, A30) {
            return (caps.page, caps.usage) == (place.page, place.usage) && caps.input >= 21;
        }
        let feature = if place.feature == 0 { 0 } else { caps.feature };
        Caps { feature, ..caps } == place
    }
}

pub fn find(device: &HidDevice) -> Option<&'static Headset> {
    HEADSETS.iter().find(|h| device.is(h.vendor, h.product) && device.has(|c| h.language.belongs(c.caps)))
}

pub fn read(device: &HidDevice, headset: &Headset) -> Vec<Reading> {
    let (id, wired) = match headset.language {
        Cable(receiver) => (id_of(headset.vendor, receiver), true),
        _ => (id(device), false),
    };
    let reading = Reading::new(id, headset.name, Kind::Headset).wired(wired);
    if matches!(headset.language, G930) {
        let reading = reading.unsure().trust(Trust::Voltage);
        let raw = device.open(Access::Features, |c| G930.belongs(c.caps)).and_then(|mut p| g930(&mut *p));
        return vec![match raw {
            Some(percent) => reading.level(percent),
            None => reading,
        }];
    }
    if matches!(headset.language, A30) {
        return vec![a30(device, reading)];
    }
    let reading = if matches!(headset.language, A50Gen3) { reading.unsure() } else { reading };
    let port = device.open(Access::Talk, |c| headset.language.belongs(c.caps));
    let level = port.and_then(|mut port| match headset.language {
        G321 => g321(&mut *port),
        A50 => a50(&mut *port),
        A50Gen3 => a50_gen3(&mut *port),
        A50Gen4 => a50_gen4(&mut *port),
        language => Centurion { port: &mut *port, language, bridge: None, mark: 1 }.level(),
    });
    vec![match level {
        Some((level, power)) => reading.level(level).power(power),
        None => reading,
    }]
}

/// USBPcap frames 201, 2390–2399 and 4432 in https://github.com/Sapd/HeadsetControl/issues/17
/// The receiver leaves old values after the short busy header, including the previous address.
/// Only accept a complete reply for BF A0. The scale is approximate, particularly on the charger.
/// https://github.com/Sapd/HeadsetControl/blob/8607b29/lib/devices/logitech_g930.hpp#L29-L31
fn g930(port: &mut dyn Port) -> Option<u8> {
    let request = [0xff, 9, 0, 0xfd, 0xf4, 0x10, 5, 0xb1, 0xbf, 0xa0, 4];
    hid::ask_by_feature(port, &request, Duration::from_millis(105), 3, |r| match r {
        [0xff, 0x0d, 5 | 7, 0xfe, 0x10, 0xf4, 8, 0xb1, 0xbf, 0xa0, 4, _, _, raw @ 44..=91, _, ..] => {
            Some(((u16::from(*raw - 44) * 100 + 23) / 47) as u8)
        }
        _ => None,
    })
}

/// A30 broadcasts a change only once every 26–31 minutes on battery. Keep it until
/// the disconnect event, with a time limit in case that event was lost.
/// https://github.com/battery-hub/battery-hub/issues/279#issuecomment-8152720205
/// https://github.com/battery-hub/battery-hub/blob/3dbfdd4/src/main/hid/drivers/logitech-f2.js#L17-L26
struct Broadcast {
    key: (u16, u32),
    when: Instant,
    level: u8,
    power: Power,
}

fn a30(device: &HidDevice, reading: Reading) -> Reading {
    static LAST: Mutex<Vec<Broadcast>> = Mutex::new(Vec::new());
    let key = (device.product, device.place);
    let reading = if device.product == 0x0050 { reading } else { reading.unsure() };
    let incoming = device.overheard(|c| A30.belongs(c.caps), Duration::from_millis(60), |_| true);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    last.retain(|entry| entry.when.elapsed() < Duration::from_secs(40 * 60));
    for frame in incoming.iter().rev() {
        let Some(body) = frame.strip_prefix(&[0xf2, 0, 0, 12, 30, 0x82, 0x40, 0, 0, 0xf2, 0]) else { continue };
        match body {
            [5, 0, 0, 0, 0, 7, 0, 0x1f, 0 | 1, ..] => last.retain(|entry| entry.key != key),
            [6, 0, 0, 0, 0, 2, 0, pct @ 0..=100, tens, state @ (0 | 2), ..] if *tens == pct / 10 * 10 => {
                last.retain(|entry| entry.key != key);
                last.push(Broadcast { key, when: Instant::now(), level: *pct, power: power(*state) });
            }
            _ => continue,
        }
        break;
    }
    match last.iter().find(|entry| entry.key == key) {
        Some(entry) => reading.level(entry.level).power(entry.power),
        None => reading,
    }
}

/// Only the 0015 with numbered reports. A link check precedes the four status fields.
/// Use different sequence numbers to keep the two replies apart. No Gen 4 battery query.
/// https://github.com/BenStein1/OpenAstroCC/blob/0d5857f/docs/FINDINGS.md#L674-L688
/// https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/blob/c46ba83/src/drivers/astro.cpp#L15-L25
fn a50_gen3(port: &mut dyn Port) -> Option<(u8, Power)> {
    let wait = Duration::from_millis(80);
    let link = hid::ask(port, &[2, 0x54], wait, |r| match r {
        [2, 2, 1, state, ..] => Some(*state),
        _ => None,
    })?;
    if link & 3 == 0 {
        return None;
    }
    hid::ask(port, &[2, 0x72, 0x41, 1], wait, |r| match r {
        [2, 2, 0x50, 2, 1, _, 0, 2, 2, _, 0, 2, 3, _, 0, 2, 4, raw, 0, ..] if raw & 127 <= 100 => {
            let level = raw & 127;
            Some((level, on_base_power(level, raw & 0x80 != 0 || link & 1 != 0)))
        }
        _ => None,
    })
}

/// Start of every question to a G735. The message comes after it.
const WRAPPER: [u8; 16] = [0xf2, 0x01, 0x05, 0x1e, 0xfa, 0x82, 0x40, 0xce, 0, 0, 0, 0x20, 0, 0, 0, 0];
/// Function of the bridge that passes a message on.
const PASS_ON: u8 = 0x10;

struct Centurion<'a> {
    port: &'a mut dyn Port,
    language: Language,
    /// Where the receiver has the bridge to the headset.
    bridge: Option<u8>,
    /// Changes with every question, so that no late answer or answer for G HUB is taken for ours.
    mark: u8,
}

enum Answer {
    Data(Vec<u8>),
    /// The headset is not there, or it does not have that feature.
    No,
}

impl Centurion<'_> {
    fn level(mut self) -> Option<(u8, Power)> {
        if let Receiver(_) = self.language {
            self.bridge = Some(self.feature(0x0003)?);
        }
        let battery = self.feature(0x0104)?;
        match self.call(battery, &[])?[..] {
            [level @ 1..=100, _, state, ..] => Some((level, power(state))),
            _ => None,
        }
    }

    fn feature(&mut self, feature: u16) -> Option<u8> {
        self.call(0, &feature.to_be_bytes())?.first().copied().filter(|index| *index != 0)
    }

    /// Call function 0 of a feature.
    fn call(&mut self, feature: u8, data: &[u8]) -> Option<Vec<u8>> {
        for _ in 0..2 {
            // From 2 to 5: G HUB and the other known programs use other numbers.
            self.mark = if self.mark < 5 { self.mark + 1 } else { 2 };
            let (mark, bridge) = (self.mark, self.bridge);
            let mut message = vec![feature, mark];
            message.extend(data);
            if let Some(bridge) = bridge {
                message.splice(0..0, [bridge, PASS_ON | mark, 0, message.len() as u8 + 1, 0]);
            }
            let question = self.language.pack(&message);
            let answer = hid::ask(self.port, &question, Duration::from_millis(400), |report| {
                // On the cable a headset may first send the question back.
                let message = self.language.unpack(report).filter(|_| !report.starts_with(&question))?;
                answer_in(message, bridge, feature, mark)
            });
            match answer {
                Some(Answer::Data(data)) => return Some(data),
                Some(Answer::No) => return None,
                None => {}
            }
        }
        None
    }
}

/// What a message means for a question about `feature`.
fn answer_in(message: &[u8], bridge: Option<u8>, feature: u8, mark: u8) -> Option<Answer> {
    let message = match (bridge, message) {
        (None, _) => message,
        // The receiver refuses, or says that the headset has gone.
        (Some(bridge), [0xff, b, function, ..]) if (*b, *function) == (bridge, PASS_ON | mark) => return Some(Answer::No),
        (Some(bridge), [b, 0, 0, 0, ..]) if *b == bridge => return Some(Answer::No),
        (Some(bridge), [b, PASS_ON, _, _, 0, message @ ..]) if *b == bridge => message,
        _ => return None,
    };
    match message {
        [0xff, f, m, ..] if (*f, *m) == (feature, mark) => Some(Answer::No),
        [f, m, data @ ..] if (*f, *m) == (feature, mark) => Some(Answer::Data(data.to_vec())),
        _ => None,
    }
}

impl Language {
    /// Put a message in a report.
    fn pack(self, message: &[u8]) -> Vec<u8> {
        match self {
            Wrapped => [&WRAPPER, message].concat(),
            _ => [self.start(), &[message.len() as u8 + 1, 0], message].concat(),
        }
    }

    /// The message that a report carries.
    fn unpack(self, report: &[u8]) -> Option<&[u8]> {
        if let Wrapped = self {
            return report.strip_prefix(&[0xf2, 0x00])?.get(14..);
        }
        match report.strip_prefix(self.start())? {
            [length, _, message @ ..] => message.get(..usize::from(*length).checked_sub(1)?),
            _ => None,
        }
    }

    fn start(self) -> &'static [u8] {
        if let Receiver(start) = self { start } else { LATER }
    }
}

fn power(state: u8) -> Power {
    match state {
        1 | 2 => Power::Charging,
        3 => Power::Full,
        _ => Power::OnBattery,
    }
}

/// `27 2b 00 0b`, ten bytes about the headset and its percentage. It does not say if it is charging,
/// and there is no answer when the headset is off.
fn g321(port: &mut dyn Port) -> Option<(u8, Power)> {
    port.flush();
    if !port.set_feature(&[0x24, 0x2b, 0x00]) {
        return None;
    }
    hid::wait_for(port, Duration::from_millis(800), &mut |report| match report {
        [0x27, 0x2b, 0x00, 0x0b, ..] => report.get(14).filter(|level| **level <= 100).map(|level| (*level, Power::OnBattery)),
        _ => None,
    })
}

/// `02 0c (length) 00 06 (0c, or 00 when nobody asked) (percentage) (?) (1 on the base)`.
fn a50(port: &mut dyn Port) -> Option<(u8, Power)> {
    let mut ask = || {
        hid::ask(port, &[0x02, 0x0c, 0x03, 0x00, 0x06, 0x0c], Duration::from_millis(500), |report| match report {
            [0x02, 0x0c, 6..=61, 0x00, 0x06, 0x00 | 0x0c, level @ 0..=100, _, on_base, ..] => {
                Some((*level, on_base_power(*level, *on_base != 0)))
            }
            _ => None,
        })
    };
    ask().or_else(ask)
}

/// The base charges the headset until it is full.
fn on_base_power(level: u8, on_base: bool) -> Power {
    match (on_base, level) {
        (false, _) => Power::OnBattery,
        (true, 100) => Power::Full,
        (true, _) => Power::Charging,
    }
}

/// `02 02 (length) (value)`: the answer does not say which question it is for. An answer to the first
/// question that came late has passed for a battery at 2% in other programs, so a level only counts when
/// two answers in a row give the same.
fn a50_gen4(port: &mut dyn Port) -> Option<(u8, Power)> {
    let mut ask = |question: u8| {
        hid::ask(port, &[0x02, question], Duration::from_millis(400), |report| match report {
            [0x02, 0x02, _, value, ..] => Some(Some(*value)),
            [0x02, 0x01, ..] => Some(None), // it refuses: there is no headset
            _ => None,
        })
        .flatten()
    };
    // Bit 0: on the base. Bit 1: on and in reach. Without them the base repeats the last level it knew.
    let state = ask(0x54)?;
    if state & 3 == 0 {
        return None;
    }
    let mut last = ask(0x7c)?;
    for _ in 0..2 {
        let value = ask(0x7c)?;
        let level = value & 0x7f;
        if value == last && level <= 100 {
            let power = match (value & 0x80 != 0, state & 1 != 0) {
                (true, _) => Power::Charging,
                (false, true) if level >= 95 => Power::Full, // on the base, which has finished
                _ => Power::OnBattery,
            };
            return Some((level, power));
        }
        last = value;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::tests::script;
    use super::*;
    use crate::hid::fake;

    fn headset(vendor: u16, product: u16, lines: &str) -> Reading {
        let language = HEADSETS.iter().find(|h| h.vendor == vendor && h.product == product).unwrap().language;
        let device = fake::device(vendor, product, language.place(), &script(lines));
        let reading = read(&device, find(&device).expect("supported")).remove(0);
        assert_eq!(device.fake.unwrap().left(), 0, "the conversation did not finish");
        reading
    }

    fn level(vendor: u16, product: u16, lines: &str) -> (Option<u8>, Power) {
        let reading = headset(vendor, product, lines);
        (reading.level, reading.power)
    }

    // The conversations are made of what owners captured on real headsets, except for our mark: the
    // low half of the byte after the feature.

    #[test]
    fn pro_x_2_through_its_receiver() {
        // The receiver says that it has taken each question, and there are answers for G HUB in the middle.
        let real = "
            51 05 00 00 02 00 03 > 51 06 00 00 0b 07 00 01 > 51 06 00 00 02 03 00 01
            51 0a 00 03 13 00 05 00 00 03 01 04 > 51 03 00 03 13
                > 51 0b 00 03 10 00 06 00 00 03 04 00 03
            51 08 00 03 14 00 03 00 04 04 > 51 03 00 03 14
                > 51 0b 00 03 10 00 06 00 04 0b 1e 1e 00
                > 51 0b 00 03 10 00 06 00 04 04 64 64 00";
        assert_eq!(level(0x046d, 0x0af7, real), (Some(100), Power::OnBattery));
    }

    #[test]
    fn a_headset_on_its_receiver_and_on_its_cable_is_the_same() {
        let receiver = "
            50 23 05 00 00 02 00 03 > 50 23 06 00 00 02 03 00 01
            50 23 0a 00 03 13 00 05 00 00 03 01 04 > 50 23 0b 00 03 10 00 06 00 00 03 06 00 03
            50 23 08 00 03 14 00 03 00 06 04 > 50 23 0b 00 03 10 00 06 00 06 04 4e 50 00";
        let receiver = headset(0x046d, 0x0b35, receiver);
        assert_eq!((receiver.level, receiver.power, receiver.wired), (Some(78), Power::OnBattery, false));
        // On the cable it may send our own question back first.
        let cable = "
            50 23 05 00 00 02 01 04 > 50 23 05 00 00 02 01 04 > 50 23 06 00 00 02 06 00 03
            50 23 03 00 06 03 > 50 23 06 00 06 03 46 46 02";
        let cable = headset(0x046d, 0x0b2e, cable);
        assert_eq!((cable.level, cable.power, cable.wired), (Some(70), Power::Charging, true));
        assert_eq!((cable.id, cable.name), (receiver.id, receiver.name));
    }

    #[test]
    fn a_headset_that_is_off() {
        let bridge = "
            50 23 05 00 00 02 00 03 > 50 23 06 00 00 02 03 00 01
            50 23 0a 00 03 13 >";
        // The receiver refuses, or says that the headset has just gone.
        for off in ["50 23 05 00 ff 03 13 0b", "50 23 05 00 03 00 00 00"] {
            assert_eq!(level(0x046d, 0x0b21, &format!("{bridge} {off}")).0, None);
        }
        // It takes the question, but nobody answers: it is asked once more.
        let again = "50 23 03 00 03 13 > -\n 50 23 0a 00 03 14 > 50 23 03 00 03 14 > -";
        assert_eq!(level(0x046d, 0x0b18, &format!("{bridge} {again}")).0, None);
        // Not even the receiver answers.
        assert_eq!(level(0x046d, 0x0b45, "50 23 05 > -\n 50 23 05 > -").0, None);
    }

    #[test]
    fn g735_inside_long_reports() {
        let real = "
            f2 01 05 1e fa 82 40 ce 00 00 00 20 00 00 00 00 00 02 01 04
                > f2 00 00 0c 1e 82 40 00 00 f2 00 08 00 00 00 00 00 0d 07
                > f2 00 00 0c 1e 82 40 00 00 f2 00 08 00 00 00 00 00 02 02 00 03
            f2 01 05 1e fa 82 40 ce 00 00 00 20 00 00 00 00 02 03
                > f2 00 00 0c 1e 82 40 00 00 f2 00 08 00 00 00 00 02 03 29 28 00";
        assert_eq!(level(0x046d, 0x0ad8, real), (Some(41), Power::OnBattery));
        // Off: the receiver answers with an error.
        let off = "
            f2 01 05 1e fa 82 40 ce 00 00 00 20 00 00 00 00 00 02 01 04
                > f2 00 00 0c 1e 82 40 00 00 f2 00 08 00 00 00 00 ff 00 02 05";
        assert_eq!(level(0x046d, 0x0ad8, off).0, None);
    }

    #[test]
    fn g930_distinguishes_the_battery_from_busy_and_other_registers() {
        use fake::Step::{Feature, SetFeature, Silence};
        let check = |replies: &[fake::Step], expected| {
            let mut steps = vec![SetFeature(fake::hex("ff 09 00 fd f4 10 05 b1 bf a0 04"))];
            steps.extend_from_slice(replies);
            let d = fake::device(0x046d, 0x0a1f, G930.place(), &steps);
            let Some(h) = find(&d) else { panic!("missing G930") };
            let r = read(&d, h).remove(0);
            assert_eq!((r.level, r.trust, r.certain), (expected, Trust::Voltage, false));
            assert!(d.fake.is_some_and(|s| s.left() == 0));
        };
        let busy = Feature(fake::hex("ff 05 03 00 00 00 00 b1 bf a0 04 f9 bf 49 47"));
        let other = Feature(fake::hex("ff 0d 07 fe 10 f4 08 b1 0b a1 04 c3 1b 4c 46"));
        let reply = Feature(fake::hex("ff 0d 07 fe 10 f4 08 b1 bf a0 04 f9 bf 49 47"));
        check(&[busy.clone(), other.clone(), reply], Some(62));
        check(&[Feature(fake::hex("ff 0d 05 fe 10 f4 08 b1 bf a0 04 ce 21 4a 47"))], Some(64));
        check(&[busy, other, Feature(fake::hex("ff 0d 07 fe 10 f4 08 b1 bf a0 04 00 00 ff 47"))], None);
        check(&[Silence, Silence, Silence], None);
        assert!(find(&fake::device(0x046d, 0x0a1f, G321.place(), &[])).is_none());
    }

    #[test]
    fn g321_answers_with_an_input_report() {
        let real = "feature 24 2b 00 > 27 2c 00 > 27 2b 00 0b 00 00 00 00 00 00 01 01 01 00 4d";
        assert_eq!(level(0x046d, 0x0b39, real), (Some(77), Power::OnBattery));
        assert_eq!(level(0x046d, 0x0b39, "feature 24 2b 00 > -").0, None);
    }

    #[test]
    fn a50_x_and_its_base() {
        // First somebody turns the volume.
        let real = "02 0c 03 00 06 0c > 02 0c 06 00 08 00 1f 00 15 > 02 0c 06 00 06 0c 49 4b";
        assert_eq!(level(0x046d, 0x0b0b, real), (Some(73), Power::OnBattery));
        assert_eq!(level(0x046d, 0x0b1c, "02 0c 03 00 06 0c > 02 0c 06 00 06 00 63 63 01"), (Some(99), Power::Charging));
        assert_eq!(level(0x046d, 0x0b1c, "02 0c 03 00 06 0c > 02 0c 06 00 06 0c 64 64 01"), (Some(100), Power::Full));
        assert_eq!(level(0x046d, 0x0b1c, "02 0c 03 > -\n 02 0c 03 > -").0, None);
    }

    #[test]
    fn a50_gen_4_needs_the_same_level_twice() {
        let base = |lines: &str| level(0x9886, 0x002c, lines);
        assert_eq!(base("02 54 > 02 02 01 02 \n 02 7c > 02 02 01 37 \n 02 7c > 02 02 01 37"), (Some(55), Power::OnBattery));
        assert_eq!(base("02 54 > 02 02 01 01 \n 02 7c > 02 02 01 64 \n 02 7c > 02 02 01 64"), (Some(100), Power::Full));
        // The state arrives once more, late, and passes for a battery at 3%.
        let late = "
            02 54 > 02 02 01 03
            02 7c > 02 02 01 03
            02 7c > 02 02 01 d5
            02 7c > 02 02 01 d5";
        assert_eq!(base(late), (Some(85), Power::Charging));
        // Off, although the base would still give the last level.
        assert_eq!(base("02 54 > 02 02 01 00").0, None);
        assert_eq!(base("02 54 > 02 02 01 02 \n 02 7c > 02 01 1f 01 00 00 00 'HID_ERROR_SLAVE_NO_SLAVE").0, None);
        assert_eq!(base("02 54 > -").0, None);
    }

    #[test]
    fn a30_keeps_only_the_last_event_for_each_receiver() {
        let charging = "> f2 00 00 0c 1e 82 40 00 00 f2 00 06 00 00 00 00 02 00 43 3c 02";
        let inconsistent = "> f2 00 00 0c 1e 82 40 00 00 f2 00 06 00 00 00 00 02 00 43 32 00";
        let gone = "> f2 00 00 0c 1e 82 40 00 00 f2 00 05 00 00 00 00 07 00 1f 01";
        for pid in [0x0050, 0x0062, 0x004f] {
            let r = headset(0x9886, pid, charging);
            assert_eq!((r.level, r.power, r.certain), (Some(67), Power::Charging, pid == 0x0050));
            assert_eq!(level(0x9886, pid, inconsistent).0, Some(67));
            assert_eq!(level(0x9886, pid, "> -").0, Some(67));
            assert_eq!(level(0x9886, pid, &format!("{charging}\n{gone}")).0, None);
            assert_eq!(level(0x9886, pid, inconsistent).0, None);
        }
    }

    #[test]
    fn a50_gen_3_needs_a_link_and_the_tagged_status_for_this_sequence() {
        let query = "02 54 > 02 02 01 02\n02 72 41 01";
        let fields = "02 01 01 00 02 02 01 00 02 03 80 00 02 04 64 00";
        let seen = |lines: &str| level(0x9886, 0x0015, lines);
        assert_eq!(seen(&format!("{query} > 02 02 50 {fields}")), (Some(100), Power::OnBattery));
        assert_eq!(seen(&format!("{query} > 02 02 10 {fields} > -")).0, None);
        assert_eq!(
            seen(&format!("{query} > 02 02 50 02 01 01 00 02 02 01 00 02 03 80 00 02 04 a3 00")),
            (Some(35), Power::Charging)
        );
        assert_eq!(seen("02 54 > 02 02 01 00").0, None);
        assert_eq!(seen(&format!("{query} > 02 02 50 02 01 > -")).0, None);
    }

    #[test]
    fn only_in_their_own_collection() {
        for headset in HEADSETS {
            let place = headset.language.place();
            for wrong in [
                Caps { usage: place.usage + 1, ..place },
                Caps { page: 0x000c, ..place },
                Caps { input: 20, ..place },
                Caps { output: 20, ..place },
            ] {
                if matches!(headset.language, A30) && wrong.output == 20 {
                    // This is a listener. The output report length is irrelevant.
                    assert!(headset.language.belongs(wrong));
                    continue;
                }
                assert!(
                    find(&fake::device(headset.vendor, headset.product, wrong, &[])).is_none(),
                    "{} {wrong:04x?}",
                    headset.name
                );
            }
        }
        let mut all: Vec<(u16, u16)> = HEADSETS.iter().map(|h| (h.vendor, h.product)).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), HEADSETS.len());
    }

    /// Whatever arrives, it must not stop the program.
    #[test]
    fn broken_reports() {
        for length in 0..=64 {
            for filling in [0x00, 0x02, 0x03, 0x10, 0x23, 0x50, 0x51, 0xf2, 0xff] {
                let report = vec![filling; length];
                for language in [Receiver(PRO_X_2), Receiver(LATER), Cable(0), Wrapped] {
                    if let Some(message) = language.unpack(&report) {
                        answer_in(message, None, filling, filling);
                        answer_in(message, Some(filling), filling, filling);
                    }
                }
            }
        }
        assert!(Receiver(PRO_X_2).unpack(&[0x51, 0x00, 0x00]).is_none());
        assert!(Receiver(PRO_X_2).unpack(&[0x51, 0xff, 0x00, 0x03]).is_none());
    }
}
