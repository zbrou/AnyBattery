//! Logitech mice, keyboards and headsets, and the wireless headsets of ASTRO.
//!
//! Nearly all of them speak HID++, in two collections of the receiver, or of the device when it is
//! on its cable: one for reports of 7 bytes (ID 10) and one for reports of 20 (ID 11). Byte 1 says
//! who is asked: ff is the receiver itself or the device on the cable, and 1 to 6 are the devices
//! paired with the receiver. There are two generations:
//!
//! - HID++ 2.0, since 2010 or so. The device has features, and where each one is has to be asked
//!   first. A question is `[11, device, feature, function << 4 | mark, data..]`, and the answer
//!   repeats those four bytes. The battery is in feature 1004 (percentage), 1000 (percentage, often
//!   in a few steps), 1001 (voltage) or, in headsets, 1f20 (voltage too). [`curves`] turns the
//!   voltage into a percentage.
//! - HID++ 1.0. The device has registers: `[10, device, 81, register, ..]`. The battery is in 0d
//!   (percentage) or in 07 (a few steps).
//!
//! The receiver keeps in its register b5 what is paired with it, with the number that each unit has
//! of its own. Reading it sends nothing to the devices, so an empty slot costs a few milliseconds.
//! That number is the same that feature 0003 gives on the cable, and that is how a mouse is
//! recognised in both places.
//!
//! This driver never writes a register. Another battery monitor makes the receiver announce its
//! devices again in every scan, so that G HUB believes that they have just been switched on. That is
//! the likely reason why a G304 forgot its G HUB macros after a minute
//! (https://github.com/ferloom/Wireless-Device-Battery-Monitor/issues/1422). It also keeps away from
//! the marks of G HUB and from the lists of features and onboard profiles.
//!
//! Windows takes the answers of a receiver for activity of the user, so nobody may be asked while the
//! user is away (https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/4274).
//!
//! Sources: Linux (hid-logitech-hidpp.c and hid-logitech-dj.c in
//! https://github.com/torvalds/linux/tree/master/drivers/hid), Solaar
//! (https://github.com/pwr-Solaar/Solaar, which also has what many devices answer), OpenLogi
//! (https://github.com/AprilNEA/OpenLogi, with recorded conversations) and HeadsetControl
//! (https://github.com/Sapd/HeadsetControl). [`headsets`] has the ones that do not speak HID++.

use super::{Driver, Model, find, id, id_of, slot_id};
use crate::hid::{Access, Bus, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading, Trust};
use crate::win::fingerprint;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

mod curves;
mod headsets;

pub const DRIVER: Driver = Driver { name: "logitech", supports: |device| Route::of(device).is_some(), read };

const LOGITECH: u16 = 0x046d;
const LENOVO: u16 = 0x17ef;

/// Receivers and how many devices they take. Any other Logitech receiver with the same two
/// collections is tried as well, but it is only shown once it has given a level.
const RECEIVERS: &[(u16, u16, u8)] = &[
    // Unifying, and then Bolt.
    (LOGITECH, 0xc52b, 6),
    (LOGITECH, 0xc532, 6),
    (LOGITECH, BOLT, 6),
    // LIGHTSPEED. c53a is inside the POWERPLAY mat and c54f is the one of the PRO X3 SUPERSTRIKE.
    (LOGITECH, 0xc539, 1),
    (LOGITECH, 0xc53a, 1),
    (LOGITECH, 0xc53d, 1),
    (LOGITECH, 0xc53f, 1),
    (LOGITECH, 0xc541, 2),
    (LOGITECH, 0xc543, 1),
    (LOGITECH, 0xc545, 2),
    (LOGITECH, 0xc547, 2),
    (LOGITECH, 0xc54d, 2),
    (LOGITECH, 0xc54f, 1),
    // Nano, which come with cheaper or older devices. c531 is the one of the G700, c537 of the G602 and
    // c535 of Dell.
    (LOGITECH, 0xc534, 2),
    (LOGITECH, 0xc518, 1),
    (LOGITECH, 0xc51a, 1),
    (LOGITECH, 0xc521, 1),
    (LOGITECH, 0xc525, 1),
    (LOGITECH, 0xc526, 1),
    (LOGITECH, 0xc52e, 1),
    (LOGITECH, 0xc52f, 1),
    (LOGITECH, 0xc531, 1),
    (LOGITECH, 0xc535, 1),
    (LOGITECH, 0xc537, 1),
    (LENOVO, 0x6042, 1),
];

/// This receiver keeps its list in another form.
const BOLT: u16 = 0xc548;

/// Wireless mice and keyboards on their cable. Many more Logitech products have a cable and these
/// collections, but no battery, so only the ones in the list are asked.
const CABLES: &[Model] = &[
    // https://github.com/pwr-Solaar/Solaar/blob/e7304c4/lib/logitech_receiver/descriptors.py#L356-L382
    Model { product: 0xc06b, kind: Kind::Mouse, name: "Logitech G700" },
    Model { product: 0xc07c, kind: Kind::Mouse, name: "Logitech G700s" },
    Model { product: 0xc081, kind: Kind::Mouse, name: "Logitech G900 Chaos Spectrum" },
    Model { product: 0xc082, kind: Kind::Mouse, name: "Logitech G403 Wireless" },
    Model { product: 0xc086, kind: Kind::Mouse, name: "Logitech G903 LIGHTSPEED" },
    Model { product: 0xc087, kind: Kind::Mouse, name: "Logitech G703 LIGHTSPEED" },
    Model { product: 0xc088, kind: Kind::Mouse, name: "Logitech G PRO Wireless" },
    Model { product: MX_VERTICAL.0, kind: Kind::Mouse, name: "Logitech MX Vertical" },
    Model { product: 0xc08d, kind: Kind::Mouse, name: "Logitech G502 LIGHTSPEED" },
    Model { product: 0xc090, kind: Kind::Mouse, name: "Logitech G703 LIGHTSPEED" },
    Model { product: 0xc091, kind: Kind::Mouse, name: "Logitech G903 LIGHTSPEED" },
    Model { product: 0xc094, kind: Kind::Mouse, name: "Logitech PRO X SUPERLIGHT" },
    Model { product: 0xc095, kind: Kind::Mouse, name: "Logitech G502 X PLUS" },
    Model { product: 0xc096, kind: Kind::Mouse, name: "Logitech G705" },
    Model { product: 0xc097, kind: Kind::Mouse, name: "Logitech G303 Shroud Edition" },
    Model { product: 0xc098, kind: Kind::Mouse, name: "Logitech G502 X LIGHTSPEED" },
    Model { product: 0xc09a, kind: Kind::Mouse, name: "Logitech PRO 2 LIGHTSPEED" },
    Model { product: 0xc09b, kind: Kind::Mouse, name: "Logitech PRO X SUPERLIGHT 2" },
    Model { product: 0xc09e, kind: Kind::Mouse, name: "Logitech G502 X PLUS" },
    Model { product: 0xc09f, kind: Kind::Mouse, name: "Logitech PRO X SUPERLIGHT 2c" },
    Model { product: 0xc0a0, kind: Kind::Mouse, name: "Logitech PRO X SUPERLIGHT 2 DEX" },
    Model { product: 0xc0a4, kind: Kind::Mouse, name: "Logitech G305 X SUPERLIGHT" },
    Model { product: 0xc0a7, kind: Kind::Mouse, name: "Logitech G304 X LIGHTSPEED" },
    Model { product: 0xc0a8, kind: Kind::Mouse, name: "Logitech PRO X2 SUPERSTRIKE" },
    Model { product: 0xc0a9, kind: Kind::Mouse, name: "Logitech PRO X3 SUPERSTRIKE" },
    Model { product: 0xc0b7, kind: Kind::Mouse, name: "Logitech PRO X1 SUPERSTRIKE" },
    Model { product: 0xc33e, kind: Kind::Keyboard, name: "Logitech G915" },
    Model { product: 0xc343, kind: Kind::Keyboard, name: "Logitech G915 TKL" },
    Model { product: 0xc347, kind: Kind::Keyboard, name: "Logitech G715" },
    Model { product: 0xc351, kind: Kind::Keyboard, name: "Logitech PRO X 60 LIGHTSPEED" },
    Model { product: 0xc352, kind: Kind::Keyboard, name: "Logitech PRO X TKL LIGHTSPEED" },
    Model { product: 0xc355, kind: Kind::Keyboard, name: "Logitech G515 LIGHTSPEED TKL" },
    Model { product: 0xc356, kind: Kind::Keyboard, name: "Logitech G915 X LIGHTSPEED" },
    Model { product: 0xc357, kind: Kind::Keyboard, name: "Logitech G915 X LIGHTSPEED TKL" },
    Model { product: 0xc35a, kind: Kind::Keyboard, name: "Logitech G517 LIGHTSPEED TKL" },
    Model { product: 0xc36d, kind: Kind::Keyboard, name: "Logitech Alto Keys K98M Plus" },
];

/// Headsets with HID++ 2.0 and feature 1f20. Their receiver answers as if it was the headset.
const HEADSETS: &[Model] = &[
    Model { product: 0x0a5b, kind: Kind::Headset, name: "Logitech G933" },
    Model { product: 0x0a66, kind: Kind::Headset, name: "Logitech G533" },
    Model { product: 0x0a87, kind: Kind::Headset, name: "Logitech G935" },
    Model { product: 0x0ab5, kind: Kind::Headset, name: "Logitech G733" },
    Model { product: 0x0aba, kind: Kind::Headset, name: "Logitech PRO X Wireless" },
    Model { product: 0x0ac4, kind: Kind::Headset, name: "Logitech G535" },
    Model { product: 0x0afe, kind: Kind::Headset, name: "Logitech G733" },
    Model { product: 0x0b1f, kind: Kind::Headset, name: "Logitech G733" },
];

/// Cable and wireless number of the MX Vertical. Its receiver keeps a number that is not the one of
/// the mouse, so this one is recognised by its model.
const MX_VERTICAL: (u16, u16) = (0xc08a, 0x407b);
/// The K750 lives on light and only tells its level after its reports are switched on, which this
/// program does not do.
const K750: u16 = 0x4002;

/// Features with the battery, from the best one to the worst.
const BATTERIES: &[u16] = &[0x1004, 0x1000, 0x1001];
const HEADSET_BATTERY: &[u16] = &[0x1f20];
/// For devices of the old generation, which have none.
const REGISTERS: &[u16] = &[];

/// What a device is for this driver.
enum Route {
    /// How many it takes, and if it is in the list.
    Receiver(u8, bool),
    Cable(&'static Model),
    Headset(&'static Model),
    Other(&'static headsets::Headset),
}

impl Route {
    fn of(device: &HidDevice) -> Option<Route> {
        if device.bus != Bus::Usb {
            return None;
        }
        if let Some(headset) = headsets::find(device) {
            return Some(Route::Other(headset));
        }
        if device.vendor == LOGITECH && device.has(|c| in_page(c, 0xff43, 0x0202, 20)) {
            return find(HEADSETS, device.product).map(Route::Headset);
        }
        if !device.has(is_short) || !device.has(is_long) {
            return None;
        }
        if let Some((_, _, slots)) = RECEIVERS.iter().find(|(vendor, product, _)| device.is(*vendor, *product)) {
            return Some(Route::Receiver(*slots, true));
        }
        match device.vendor {
            LOGITECH if device.product >> 8 == 0xc5 => Some(Route::Receiver(6, false)),
            LOGITECH if matches!(device.product, 0xc06b | 0xc07c) && !device.has(|c| in_page(c, 0xff00, 1, 7)) => None,
            LOGITECH => find(CABLES, device.product).map(Route::Cable),
            _ => None,
        }
    }
}

fn in_page(collection: &Collection, page: u16, usage: u16, length: u16) -> bool {
    let caps = collection.caps;
    (caps.page, caps.usage, caps.input, caps.output) == (page, usage, length, length)
}

/// The collection for reports of 7 bytes. The newest products have it in another page.
fn is_short(c: &Collection) -> bool {
    in_page(c, 0xff00, 0x0001, 7) || in_page(c, 0xff43, 0x0301, 7)
}

fn is_long(c: &Collection) -> bool {
    in_page(c, 0xff00, 0x0002, 20) || in_page(c, 0xff43, 0x0302, 20) || in_page(c, 0xff43, 0x0202, 20)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    match Route::of(device) {
        Some(Route::Receiver(slots, listed)) => receiver(device, slots, listed),
        Some(Route::Cable(model)) if matches!(model.product, 0xc06b | 0xc07c) => vec![g700(device, model)],
        Some(Route::Cable(model)) => direct(device, model).map(|reading| reading.wired(true)).into_iter().collect(),
        Some(Route::Headset(model)) => direct(device, model).into_iter().collect(),
        Some(Route::Other(headset)) => headsets::read(device, headset),
        None => Vec::new(),
    }
}

/// How long to wait for a device the first time. One that is awake answers in about 10 ms.
const FIRST_WAIT: Duration = Duration::from_millis(350);
/// How long all the devices of a receiver may take when somebody does not answer.
const LONGEST: Duration = Duration::from_millis(1_200);

fn receiver(device: &HidDevice, slots: u8, listed: bool) -> Vec<Reading> {
    let Some(mut link) = Link::open(device) else { return Vec::new() };
    let start = Instant::now();
    let list = link.paired(device, slots);
    let has_list = list.is_some();
    let mut devices = match list {
        Some(list) if !list.is_empty() => list,
        // The oldest and the newest ones do not say what they have: ask whoever is there. What was
        // in a list before and is not any more has been removed from the receiver.
        list => {
            let known = |slot| recall(device, slot).filter(|k| k.product == 0 || list.is_none());
            let anyone = |slot| (slot <= 2).then(|| Known::new(device, slot, BATTERIES));
            (1..=slots).filter_map(|slot| known(slot).or_else(|| anyone(slot))).collect()
        }
    };

    link.patience = FIRST_WAIT.min(LONGEST / (devices.len() as u32 + 1));
    let mut answers: Vec<Answer> = devices.iter_mut().map(|known| link.level(device, known)).collect();
    // The first question wakes up some devices, which need up to a second for it. Those that said nothing are
    // asked once more, while there is time.
    let silent = answers.iter().filter(|a| matches!(a, Err(No::Silence))).count() as u32;
    link.patience = (LONGEST.saturating_sub(start.elapsed()) / silent.max(1)).max(Duration::from_millis(200));
    for (known, answer) in devices.iter_mut().zip(&mut answers) {
        if matches!(answer, Err(No::Silence)) && start.elapsed() < LONGEST {
            *answer = link.level(device, known);
        }
    }

    let mut readings: Vec<Reading> = Vec::new();
    for (mut known, answer) in devices.into_iter().zip(answers) {
        // While it does not say its name there is a shorter one in the receiver. The old generation has no other.
        if known.name.is_none() && known.short_name.is_none() && known.product != 0 && has_list {
            known.short_name = link.stored_name(device, known.slot).map(|name| title(device, &name));
        }
        // Not all the old ones can tell their level.
        let sure = listed && !known.features.is_empty();
        let kind = known.kind;
        let Some(reading) = finish(known, answer, || plain_name(device, kind)) else { continue };
        let mut reading = if sure { reading } else { reading.unsure() };
        if device.is(LOGITECH, 0xc531) {
            reading.id = id(device);
        }
        // A receiver can keep the same device in two slots after pairing it again. Only one of them works.
        match readings.iter_mut().find(|r| r.id == reading.id) {
            Some(other) if other.level.is_none() => *other = reading,
            Some(_) => {}
            None => readings.push(reading),
        }
    }
    readings
}

/// Only HID++ 1.0 register 07, at device index zero on the cable. This pair shares the C531 receiver.
/// https://github.com/hex-dump/perihub/blob/c0e478e/docs/protocols/logitech-hidpp10.md#L23-L50
/// https://github.com/pwr-Solaar/Solaar/blob/e7304c4/lib/logitech_receiver/hidpp10_constants.py#L188
fn g700(device: &HidDevice, model: &Model) -> Reading {
    let mut reading = Reading::new(id_of(LOGITECH, 0xc531), model.name, model.kind).unsure().wired(true).trust(Trust::Steps);
    let Some(mut port) = device.open(Access::Talk, |c| in_page(c, 0xff00, 1, 7)) else { return reading };
    let question = [SHORT, 0, 0x81, 7, 0, 0, 0];
    if let Some(charge) = crate::hid::ask(&mut *port, &question, FIRST_WAIT, |r| match r {
        [SHORT, 0, 0x81, 7, step, state, _] => register_07(&[*step, *state]).ok(),
        _ => None,
    }) {
        reading.level = charge.level;
        reading.power = charge.power;
    }
    reading
}

/// A device on its cable, or a headset, which its receiver speaks for.
fn direct(device: &HidDevice, model: &Model) -> Option<Reading> {
    let mut known = recall(device, SELF).unwrap_or_else(|| {
        let mut new = Known::new(device, SELF, if model.kind == Kind::Headset { HEADSET_BATTERY } else { BATTERIES });
        new.product = model.product;
        new.kind = model.kind;
        if model.kind == Kind::Headset {
            new.id = id(device);
            new.name = Some(model.name.to_string());
        } else if model.product == MX_VERTICAL.0 {
            new.id = id_of(LOGITECH, MX_VERTICAL.1);
        }
        new
    });
    let answer = Link::open(device).map_or(Err(No::Silence), |mut link| match link.level(device, &mut known) {
        Err(No::Silence) => link.level(device, &mut known),
        answer => answer,
    });
    finish(known, answer, || model.name.to_string())
}

/// Remember what was learnt and make the reading, unless there is no battery or nobody has said who it is.
fn finish(mut known: Known, answer: Answer, name: impl FnOnce() -> String) -> Option<Reading> {
    if let Ok(Some(Charge { level: Some(level), .. })) = answer {
        known.level = Some(level);
    }
    remember(&known);
    let charge = match answer {
        Ok(None) => return None,
        Ok(charge) => charge,
        Err(_) => None,
    };
    if known.id.is_empty() {
        return None;
    }
    let name = known.name.or(known.short_name).unwrap_or_else(name);
    let mut reading = Reading::new(known.id, name, known.kind);
    if let Some(charge) = charge {
        reading = reading.power(charge.power).trust(charge.trust);
        // Some devices do not know their level while they charge: the last one is close.
        reading.level = charge.level.or(known.level);
    }
    Some(reading)
}

/// What has been learnt about a device. It is kept while the program runs, so that the next scans
/// need one question instead of ten.
#[derive(Clone)]
struct Known {
    /// The receiver, or the device on its cable.
    place: u32,
    slot: u8,
    /// Identity, empty until it is known.
    id: String,
    /// Its number on the air, or the one of its cable. Zero when it is not known.
    product: u16,
    name: Option<String>,
    /// The one that its receiver keeps.
    short_name: Option<String>,
    kind: Kind,
    /// Where to look for the battery.
    features: &'static [u16],
    battery: Option<Battery>,
    level: Option<u8>,
}

impl Known {
    fn new(device: &HidDevice, slot: u8, features: &'static [u16]) -> Known {
        Known {
            place: device.place,
            slot,
            id: String::new(),
            product: 0,
            name: None,
            short_name: None,
            kind: Kind::Other,
            features,
            battery: None,
            level: None,
        }
    }
}

static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());

fn recall(device: &HidDevice, slot: u8) -> Option<Known> {
    let all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().find(|k| (k.place, k.slot) == (device.place, slot)).cloned()
}

fn remember(known: &Known) {
    let mut all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|k| (k.place, k.slot) != (known.place, known.slot));
    all.push(known.clone());
}

/// Identity from the number of a unit, if it has one. The number itself is not kept anywhere.
fn unit_id(number: &[u8]) -> Option<String> {
    let blank = number.iter().all(|b| *b == 0) || number.iter().all(|b| *b == 0xff);
    (!blank).then(|| format!("046d:unit:{:08x}", fingerprint(&format!("{number:02x?}"))))
}

/// How a device gives its level.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Battery {
    /// Feature 1004, with its index in this device. The same for the others.
    Unified(u8),
    /// Feature 1000, and what its percentages are worth.
    Status(u8, Trust),
    /// Feature 1001.
    Voltage(u8),
    /// Feature 1f20.
    Headset(u8),
    Register(u8),
    Nothing,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Charge {
    level: Option<u8>,
    power: Power,
    trust: Trust,
}

/// Why there is no data.
#[derive(Clone, Copy, PartialEq, Debug)]
enum No {
    /// Nobody answered.
    Silence,
    /// The device is off, asleep or too far.
    Away,
    /// It is a device of the old generation.
    Old,
    /// It does not have that, or it is not what we expected.
    Refused,
}

/// Nothing inside means that the device has no battery.
type Answer = Result<Option<Charge>, No>;

const SHORT: u8 = 0x10;
const LONG: u8 = 0x11;
/// The receiver itself, or a device that is not behind one.
const SELF: u8 = 0xff;

/// The two collections of HID++. Questions to HID++ 2.0 devices are always long, the only ones that
/// are answered on a cable, and the ones for registers always short, the only ones that a Bolt receiver
/// answers. A receiver gives errors in short reports and nearly all the rest in long ones.
struct Link {
    long: Box<dyn Port>,
    short: Option<Box<dyn Port>>,
    /// Changes with every question.
    mark: u8,
    /// How long to wait for a device.
    patience: Duration,
}

impl Link {
    fn open(device: &HidDevice) -> Option<Link> {
        let long = device.open(Access::Talk, is_long)?;
        Some(Link { long, short: device.open(Access::Talk, is_short), mark: 5, patience: FIRST_WAIT })
    }

    /// Send a question and return the data of its answer, which starts by repeating bytes 1 to 3.
    /// `echo` is how many bytes of the data of the question are repeated as well.
    fn ask(&mut self, question: &[u8], echo: usize, patience: Duration) -> Result<Vec<u8>, No> {
        let (Some(start), Some(echo)) = (question.get(1..4), question.get(4..4 + echo)) else { return Err(No::Refused) };
        let answer = |report: &[u8]| {
            let [SHORT | LONG, report @ ..] = report else { return None };
            match report {
                // Errors repeat the question one byte later. 8f comes from receivers and old devices.
                [device, kind @ (0x8f | 0xff), a, b, code, ..] if [*device, *a, *b] == *start => Some(Err((*kind, *code))),
                _ => report.strip_prefix(start).filter(|data| data.starts_with(echo)).map(|data| Ok(data.to_vec())),
            }
        };
        for _ in 0..2 {
            self.long.flush();
            let mut short = self.short.as_mut();
            if let Some(short) = &mut short {
                short.flush();
            }
            let sent = match (question.first(), short) {
                (Some(&SHORT), Some(short)) => short.write(question),
                (Some(&LONG), _) => self.long.write(question),
                _ => false,
            };
            let heard = if sent { self.hear(patience, &answer) } else { None };
            return match heard {
                None => Err(No::Silence),
                Some(Ok(data)) => Ok(data),
                // Busy.
                Some(Err((0x8f, 0x07) | (0xff, 0x08))) => {
                    self.long.pause(Duration::from_millis(50));
                    continue;
                }
                Some(Err((0x8f, 0x01))) => Err(No::Old),
                // It cannot connect, there is nothing in that slot, or it does not answer to the receiver.
                Some(Err((0x8f, 0x04 | 0x08 | 0x09))) => Err(No::Away),
                Some(Err(_)) => Err(No::Refused),
            };
        }
        Err(No::Silence)
    }

    /// Listen to both collections until `answer` recognises something. Rounds are counted as well as time,
    /// because a receiver that has just been unplugged fails at once, over and over.
    fn hear<T>(&mut self, patience: Duration, answer: &dyn Fn(&[u8]) -> Option<T>) -> Option<T> {
        let round = if self.short.is_some() { Duration::from_millis(10) } else { patience };
        let start = Instant::now();
        let mut rounds = patience.as_millis() / round.as_millis().max(1);
        while rounds > 0 {
            let left = patience.checked_sub(start.elapsed())?;
            let heard = self.long.read(round.min(left)).or_else(|| self.short.as_mut()?.read(Duration::from_millis(2)));
            match heard {
                Some(report) => {
                    if let Some(found) = answer(&report) {
                        return Some(found);
                    }
                }
                None => rounds -= 1,
            }
        }
        None
    }

    /// Call a function of a feature. The mark is different every time, so that an answer that comes late is not
    /// taken for the next one, and none is used by G HUB or by the other known programs.
    fn call(&mut self, slot: u8, feature: u8, function: u8, data: &[u8]) -> Result<Vec<u8>, No> {
        self.mark = if self.mark < 5 { self.mark + 1 } else { 2 };
        let question = [&[LONG, slot, feature, function << 4 | self.mark], data].concat();
        self.ask(&question, 0, self.patience)
    }

    /// Where a device has a feature, if it has it.
    fn feature(&mut self, slot: u8, feature: u16) -> Result<Option<u8>, No> {
        let data = self.call(slot, 0, 0, &feature.to_be_bytes())?;
        Ok(data.first().copied().filter(|index| *index != 0))
    }

    /// A register of a device of the old generation.
    fn register(&mut self, slot: u8, register: u8) -> Result<Vec<u8>, No> {
        self.ask(&[SHORT, slot, 0x81, register, 0, 0, 0], 0, self.patience)
    }

    /// Something that the receiver remembers. It answers by itself, without asking the devices.
    fn memory(&mut self, what: u8, part: u8) -> Result<Vec<u8>, No> {
        let question = [SHORT, SELF, 0x83, 0xb5, what, part, 0];
        let echo = if part == 0 { 1 } else { 2 };
        let wait = Duration::from_millis(200);
        match self.ask(&question, echo, wait) {
            Err(No::Silence) => self.ask(&question, echo, wait),
            answer => answer,
        }
    }

    /// The devices paired with the receiver, asleep or not. Nothing if it does not know.
    fn paired(&mut self, device: &HidDevice, slots: u8) -> Option<Vec<Known>> {
        // The receivers with the collections in the new page only pass questions on: they have no registers.
        if !device.has(|c| in_page(c, 0xff00, 0x0001, 7)) {
            return None;
        }
        let bolt = device.product == BOLT;
        let mut found = Vec::new();
        for slot in 1..=slots {
            let entry = match self.memory(if bolt { 0x50 + slot } else { 0x1f + slot }, 0) {
                Ok(entry) => entry,
                Err(No::Silence) => return None,
                Err(_) => continue, // empty
            };
            let (product, kind) = match entry[..] {
                [_, kind, low, high, ..] if bolt => (u16::from_be_bytes([high, low]), kind),
                [_, _, _, high, low, _, _, kind, ..] if !bolt => (u16::from_be_bytes([high, low]), kind),
                _ => continue,
            };
            if product == 0 || product == K750 {
                continue;
            }
            let before = recall(device, slot).filter(|k| k.product == product);
            let unit = match &before {
                _ if bolt => entry.get(4..8).and_then(unit_id),
                Some(_) => None, // it was asked the first time
                None => self.memory(0x2f + slot, 0).ok().and_then(|data| data.get(1..5).and_then(unit_id)),
            };
            let id = match (unit, &before) {
                _ if product == MX_VERTICAL.1 => id_of(LOGITECH, product),
                (Some(id), _) => id,
                (None, Some(before)) => before.id.clone(),
                (None, None) => slot_id(device, format_args!("{product:04x}")),
            };
            found.push(before.filter(|k| k.id == id).unwrap_or_else(|| Known {
                id,
                product,
                kind: paired_kind(kind),
                ..Known::new(device, slot, if product < 0x4000 { REGISTERS } else { BATTERIES })
            }));
        }
        Some(found)
    }

    /// The name that the receiver keeps of a device, for when it sleeps.
    fn stored_name(&mut self, device: &HidDevice, slot: u8) -> Option<String> {
        if device.product != BOLT {
            // Its length and up to 14 letters.
            let data = self.memory(0x3f + slot, 0).ok()?;
            return readable(data.get(2..)?, *data.get(1)?);
        }
        // Its length and the first 13 letters, and then the rest.
        let first = self.memory(0x60 + slot, 1).ok()?;
        let length = *first.get(2)?;
        let mut name = first.get(3..)?.to_vec();
        if usize::from(length) > name.len() {
            name.extend(self.memory(0x60 + slot, 2).ok()?.get(2..)?);
        }
        readable(&name, length)
    }

    /// Ask a device for its level and, the first time, who it is.
    fn level(&mut self, device: &HidDevice, known: &mut Known) -> Answer {
        let slot = known.slot;
        let battery = match known.battery {
            Some(battery) => battery,
            None => *known.battery.insert(self.find_battery(slot, known.features)?),
        };
        let charge = match battery {
            Battery::Nothing => return Ok(None),
            Battery::Unified(index) => self.call(slot, index, 1, &[]).and_then(|data| unified(&data)),
            Battery::Status(index, trust) => self.call(slot, index, 0, &[]).and_then(|data| status(&data, trust)),
            Battery::Voltage(index) => self.call(slot, index, 0, &[]).and_then(|data| voltage(&data, known.product)),
            Battery::Headset(index) => self.call(slot, index, 0, &[]).and_then(|data| headset_voltage(&data, known.product)),
            Battery::Register(0x0d) => self.register(slot, 0x0d).and_then(|data| register_0d(&data)),
            Battery::Register(register) => self.register(slot, register).and_then(|data| register_07(&data)),
        };
        if charge == Err(No::Refused) {
            known.battery = None; // look for it again the next time: the device may have a new firmware
        }
        let charge = charge?;
        // The old generation has no features to ask these things.
        let old = matches!(battery, Battery::Register(_));
        if known.id.is_empty() {
            let unit = if old { None } else { self.unit(slot)? };
            known.id = unit.unwrap_or_else(|| if slot == SELF { id(device) } else { slot_id(device, slot) });
        }
        if known.name.is_none()
            && !old
            && let Some((name, kind)) = self.describe(slot)
        {
            known.name = Some(title(device, &name));
            known.kind = kind.unwrap_or(known.kind);
        }
        Ok(Some(charge))
    }

    /// Find out how a device gives its level.
    fn find_battery(&mut self, slot: u8, features: &[u16]) -> Result<Battery, No> {
        for feature in features {
            let index = match self.feature(slot, *feature) {
                Ok(Some(index)) => index,
                Ok(None) => continue,
                Err(No::Old) => return self.find_register(slot),
                Err(no) => return Err(no),
            };
            return Ok(match feature {
                0x1004 => Battery::Unified(index),
                0x1000 => {
                    // With less than ten levels, or without that bit, the percentages are names for a few steps.
                    let ability = self.call(slot, index, 1, &[]).unwrap_or_default();
                    let fine = matches!(ability[..], [levels, flags, ..] if levels >= 10 && flags & 2 != 0);
                    Battery::Status(index, if fine { Trust::Exact } else { Trust::Steps })
                }
                0x1001 => Battery::Voltage(index),
                _ => Battery::Headset(index),
            });
        }
        match features {
            [] => self.find_register(slot),
            // It surely has one, so this is not a good moment to ask.
            HEADSET_BATTERY => Err(No::Refused),
            _ => Ok(Battery::Nothing),
        }
    }

    fn find_register(&mut self, slot: u8) -> Result<Battery, No> {
        for register in [0x0d, 0x07] {
            match self.register(slot, register) {
                Ok(_) => return Ok(Battery::Register(register)),
                Err(No::Refused | No::Old) => {}
                Err(no) => return Err(no),
            }
        }
        Ok(Battery::Nothing)
    }

    /// Feature 0003: identity of this very unit.
    fn unit(&mut self, slot: u8) -> Result<Option<String>, No> {
        let Some(index) = self.feature(slot, 0x0003)? else { return Ok(None) };
        Ok(self.call(slot, index, 0, &[])?.get(1..5).and_then(unit_id))
    }

    /// Feature 0005: the name, in pieces of 16 letters, and what the device is.
    fn describe(&mut self, slot: u8) -> Option<(String, Option<Kind>)> {
        let index = self.feature(slot, 0x0005).ok()??;
        let length = *self.call(slot, index, 0, &[]).ok()?.first()?;
        let mut name = Vec::new();
        for from in (0..length.min(64)).step_by(16) {
            name.extend(self.call(slot, index, 1, &[from]).ok()?.get(..16)?);
        }
        let kind = match self.call(slot, index, 2, &[]).ok()?.first()? {
            0 | 2 => Some(Kind::Keyboard),
            3..=5 => Some(Kind::Mouse),
            8 => Some(Kind::Headset),
            11 | 12 => Some(Kind::Gamepad),
            _ => None,
        };
        Some((readable(&name, length)?, kind))
    }
}

/// What a receiver says that a device is.
fn paired_kind(code: u8) -> Kind {
    match code & 0x0f {
        0x1 | 0x3 => Kind::Keyboard,
        0x2 | 0x8 | 0x9 => Kind::Mouse,
        0xb | 0xc => Kind::Gamepad,
        0xd => Kind::Headset,
        _ => Kind::Other,
    }
}

/// Feature 1004: percentage, a bit for one of four steps, and the state.
fn unified(data: &[u8]) -> Result<Charge, No> {
    let [percent @ 0..=100, step, state, ..] = data[..] else { return Err(No::Refused) };
    let power = match state {
        1 | 2 => Power::Charging,
        3 => Power::Full,
        _ => Power::OnBattery,
    };
    let (level, trust) = match (percent, step & 0x0f) {
        (1.., _) => (Some(percent), Trust::Exact),
        _ if power == Power::Full => (Some(100), Trust::Exact),
        // It does not count percentages. These are the ones that Solaar gives to each step.
        (0, 8..) => (Some(90), Trust::Steps),
        (0, 4..) => (Some(50), Trust::Steps),
        (0, 2..) => (Some(20), Trust::Steps),
        (0, 1) => (Some(5), Trust::Steps),
        (0, 0) => (None, Trust::Steps),
    };
    Ok(Charge { level, power, trust })
}

/// Feature 1000: percentage, the next one that it will give, and the state. The percentage is zero when the
/// device does not know it, as many do while they charge.
fn status(data: &[u8], trust: Trust) -> Result<Charge, No> {
    let [percent @ 0..=100, _, state, ..] = data[..] else { return Err(No::Refused) };
    let known = (percent > 0 || state == 0).then_some(percent);
    Ok(match state {
        1 | 2 | 4 => Charge { level: known, power: Power::Charging, trust },
        3 => Charge { level: Some(100), power: Power::Full, trust: Trust::Exact },
        _ => Charge { level: known, power: Power::OnBattery, trust },
    })
}

/// Feature 1001: millivolts and flags. The first bit is power from the cable, and the last three what it does
/// with it.
fn voltage(data: &[u8], product: u16) -> Result<Charge, No> {
    let [high, low, flags, ..] = data[..] else { return Err(No::Refused) };
    let power = match flags & 0x87 {
        0x80 => Power::Charging,
        0x81 => Power::Full,
        _ => Power::OnBattery,
    };
    from_voltage(u16::from_be_bytes([high, low]), power, product)
}

/// Feature 1f20: millivolts and flags. The receiver also answers when the headset is off.
fn headset_voltage(data: &[u8], product: u16) -> Result<Charge, No> {
    let [high, low, flags, ..] = data[..] else { return Err(No::Refused) };
    let power = match flags & 0x0f {
        1 => Power::OnBattery,
        3 => Power::Charging,
        5 | 7 => Power::Full,
        _ => return Err(No::Away),
    };
    from_voltage(u16::from_be_bytes([high, low]), power, product)
}

fn from_voltage(millivolts: u16, power: Power, product: u16) -> Result<Charge, No> {
    if !(2_800..=4_500).contains(&millivolts) {
        return Err(No::Refused);
    }
    let trust = if power == Power::Full { Trust::Exact } else { Trust::Voltage };
    Ok(Charge { level: Some(curves::percent(product, power, millivolts)), power, trust })
}

/// Register 0d: percentage, something else, and the state in the first two bits of the third byte.
fn register_0d(data: &[u8]) -> Result<Charge, No> {
    let [percent @ 0..=100, _, state, ..] = data[..] else { return Err(No::Refused) };
    let power = match state >> 6 {
        1 => Power::Charging,
        2 => Power::Full,
        _ => Power::OnBattery,
    };
    Ok(Charge { level: Some(percent), power, trust: Trust::Exact })
}

/// Register 07: a step from 1 to 7 and the state. The percentages are the ones of Solaar.
fn register_07(data: &[u8]) -> Result<Charge, No> {
    let [step @ 0..=7, state, ..] = data[..] else { return Err(No::Refused) };
    let power = match state {
        0x21 | 0x24 | 0x25 => Power::Charging,
        0x22 | 0x26 => Power::Full,
        _ => Power::OnBattery,
    };
    let level = match (power, step) {
        (Power::Full, _) => Some(100),
        (_, 7) => Some(90),
        (_, 5 | 6) => Some(50),
        (_, 3 | 4) => Some(20),
        (_, 1 | 2) => Some(5),
        (Power::OnBattery, _) => Some(0),
        _ => None,
    };
    Ok(Charge { level, power, trust: Trust::Steps })
}

/// The letters of a name, without what fills it up.
fn readable(name: &[u8], length: u8) -> Option<String> {
    let letters = name.iter().take(length.into()).filter(|b| (b' '..=b'~').contains(b)).map(|b| char::from(*b));
    let name: String = letters.collect();
    (!name.trim().is_empty()).then(|| name.trim().to_string())
}

/// Words that say what a product is. They are not part of the name it is sold with.
const PLAIN_WORDS: &str = "wireless bluetooth multi-device mobile gaming rgb illuminated advanced ergonomic touch \
    rechargeable living-room all-in-one solar mouse keyboard trackball touchpad";

/// Names that are short or different inside the device, already without the words above.
const REAL_NAMES: &[(&str, &str)] = &[
    ("PRO X", "PRO X SUPERLIGHT"),
    ("PRO X 2", "PRO X SUPERLIGHT 2"),
    ("PRO X 2 DEX", "PRO X SUPERLIGHT 2 DEX"),
    ("PRO X 2 Superstrike", "PRO X2 SUPERSTRIKE"),
    ("G Pro", "G PRO Wireless"),
    ("G515 LS TKL", "G515 LIGHTSPEED TKL"),
    ("MX MCHNCL", "MX Mechanical"),
    ("MX MCHNCL M", "MX Mechanical Mini"),
    ("MX KEYS S", "MX Keys S"),
    ("MX Keys B", "MX Keys for Business"),
    ("MX Master 3 B", "MX Master 3 for Business"),
    ("MX Anywhere 3B", "MX Anywhere 3 for Business"),
    ("POP", "POP Mouse"),
];

/// "G502 LIGHTSPEED Wireless Gaming Mouse" is the Logitech G502 LIGHTSPEED, and "Wireless Mouse MX Master 3"
/// the Logitech MX Master 3.
fn title(device: &HidDevice, name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let plain = |word: &&str| PLAIN_WORDS.split(' ').any(|p| p.eq_ignore_ascii_case(word));
    // If all the words are plain there is no better name.
    let first = words.iter().position(|w| !plain(w)).unwrap_or(0);
    let words = words.get(first..).unwrap_or_default();
    let end = words.iter().position(plain).filter(|end| *end > 0).unwrap_or(words.len());
    // "Zone Touch Mouse T400": the model comes after the plain words.
    let model_after = words.iter().skip(end).any(|w| w.contains(|c: char| c.is_ascii_digit()));
    let words = if model_after { words } else { words.get(..end).unwrap_or_default() };
    let words: Vec<&str> = words.iter().map(|w| if w.eq_ignore_ascii_case("lightspeed") { "LIGHTSPEED" } else { *w }).collect();
    let short = words.join(" ");
    let name =
        REAL_NAMES.iter().find(|(inside, _)| inside.eq_ignore_ascii_case(&short)).map_or(short.as_str(), |(_, real)| *real);
    let has_brand = ["Logi", "Dell", "Lenovo"].iter().any(|brand| name.starts_with(brand));
    if has_brand { name.to_string() } else { format!("{} {name}", brand(device)) }
}

fn brand(device: &HidDevice) -> &'static str {
    if device.vendor == LENOVO { "Lenovo" } else { "Logitech" }
}

/// For a device that has no name anywhere.
fn plain_name(device: &HidDevice, kind: Kind) -> String {
    let what = match kind {
        Kind::Mouse => " mouse",
        Kind::Keyboard => " keyboard",
        Kind::Headset => " headset",
        _ => "",
    };
    format!("{}{what}", brand(device))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake, fake::Step, fake::Step::*};

    /// A conversation. Every line has a question and, after each ">", a report that comes back, or "-" if there
    /// is a silence. The bytes are in hexadecimal, and what follows a ' is text.
    pub(super) fn script(lines: &str) -> Vec<Step> {
        let bytes = |report: &str| {
            let (numbers, text) = report.split_once('\'').unwrap_or((report, ""));
            let mut bytes: Vec<u8> = numbers.split_whitespace().map(|n| u8::from_str_radix(n, 16).unwrap()).collect();
            bytes.extend(text.bytes());
            bytes
        };
        let answer = |report: &str| if report == "-" { Silence } else { Input(bytes(report)) };
        let mut steps = Vec::new();
        for line in lines.lines().map(|line| format!(" {}", line.trim_start())) {
            let mut reports = line.split(" > ");
            // Without a question the line goes on with the answers of the one before.
            let question = reports.next().map(str::trim).filter(|question| !question.is_empty());
            steps.extend(question.map(|question| match question.strip_prefix("feature ") {
                Some(question) => SetFeature(bytes(question)),
                None => Write(bytes(question)),
            }));
            steps.extend(reports.map(answer));
        }
        steps
    }

    const fn caps(page: u16, usage: u16, length: u16) -> Caps {
        Caps { page, usage, input: length, output: length, feature: 0 }
    }
    const USUAL: &[Caps] = &[caps(0xff00, 1, 7), caps(0xff00, 2, 20)];
    const NEWEST: &[Caps] = &[caps(0xff43, 0x0301, 7), caps(0xff43, 0x0302, 20)];
    const HEADSET: &[Caps] = &[caps(0xff43, 0x0202, 20)];

    /// A receiver or a device: where it is, its product and its collections. What is learnt is kept by place, so
    /// every test needs its own.
    struct At(u32, u16, &'static [Caps]);

    impl At {
        fn scan(&self, lines: &str) -> Vec<Reading> {
            let mut device = fake::device_with(LOGITECH, self.1, self.2, &script(lines));
            device.place = self.0;
            assert!((DRIVER.supports)(&device));
            let readings = read(&device);
            assert_eq!(device.fake.unwrap().left(), 0, "the conversation did not finish");
            readings
        }
    }

    /// Name, level, power and trust.
    fn said(reading: &Reading) -> (&str, Option<u8>, Power, Trust) {
        (&reading.name, reading.level, reading.power, reading.trust)
    }

    // The conversations are made of pieces recorded from real devices (by OpenLogi, Solaar and the battery
    // monitors named above), with our mark in the low half of byte 3. Some names and unit numbers are invented.

    #[test]
    fn g700_cables_do_not_probe_for_features() {
        for (product, name) in [(0xc06b, "Logitech G700"), (0xc07c, "Logitech G700s")] {
            let cable = At(171, product, USUAL);
            let r = cable.scan("10 00 81 07 00 00 00 > 10 01 81 07 07 00 00 > 10 00 81 07 05 21 00").remove(0);
            assert_eq!(said(&r), (name, Some(50), Power::Charging, Trust::Steps));
            assert_eq!((r.id.as_str(), r.wired, r.certain), ("046d:c531", true, false));
            assert_eq!(cable.scan("10 00 81 07 > 10 00 81 07 ff 00 00 > -")[0].level, None);
            assert!(!(DRIVER.supports)(&fake::device_with(LOGITECH, product, NEWEST, &[])));
        }
    }

    #[test]
    fn a_mouse_on_a_lightspeed_receiver() {
        let receiver = At(101, 0xc547, USUAL);
        let first = receiver.scan(
            "
            10 ff 83 b5 20 > 11 ff 83 b5 20 51 01 40 b1 00 00 02
            10 ff 83 b5 30 > 11 ff 83 b5 30 5e 50 c0 67 0e 40 a0 00 0f
            10 ff 83 b5 21 > 10 ff 8f 83 b5 03 00
            11 01 00 02 10 04 > 11 01 00 02 06 00 05
            11 01 06 13 > 11 01 06 13 45 04 00
            11 01 00 04 00 05 > 11 01 00 04 03
            11 01 03 05 > 11 01 03 05 27
            11 01 03 12 00 > 11 01 03 12 'G502 X LIGHTSPEE
            11 01 03 13 10 > 11 01 03 13 'D Wireless Gamin
            11 01 03 14 20 > 11 01 03 14 'g Mouse
            11 01 03 25 > 11 01 03 25 03",
        );
        assert_eq!(first.len(), 1);
        assert_eq!(said(&first[0]), ("Logitech G502 X LIGHTSPEED", Some(69), Power::OnBattery, Trust::Exact));
        assert_eq!((first[0].kind, first[0].certain, first[0].wired), (Kind::Mouse, true, false));

        // The next time there is only one question for the mouse.
        let list = "
            10 ff 83 b5 20 > 11 ff 83 b5 20 51 01 40 b1 00 00 02
            10 ff 83 b5 21 > 10 ff 8f 83 b5 03 00\n";
        let second = receiver.scan(&format!("{list} 11 01 06 12 > 11 01 06 12 44 04 01"));
        assert_eq!(said(&second[0]), ("Logitech G502 X LIGHTSPEED", Some(68), Power::Charging, Trust::Exact));
        assert_eq!(second[0].id, first[0].id);

        // Off: the receiver says so and the mouse keeps its place in the list.
        let off = receiver.scan(&format!("{list} 11 01 06 12 > 10 01 8f 06 12 09 00"));
        assert_eq!(said(&off[0]), ("Logitech G502 X LIGHTSPEED", None, Power::OnBattery, Trust::Exact));
        assert_eq!(off[0].id, first[0].id);
    }

    #[test]
    fn three_devices_on_a_unifying_receiver() {
        let readings = At(102, 0xc52b, USUAL).scan(
            "
            10 ff 83 b5 20 > 11 ff 83 b5 20 09 08 40 69 04 02 02 07
            10 ff 83 b5 30 > 11 ff 83 b5 30 01 02 03 04
            10 ff 83 b5 21 > 11 ff 83 b5 21 09 08 10 1b 04 02 02 07
            10 ff 83 b5 31 > 11 ff 83 b5 31 05 06 07 08
            10 ff 83 b5 22 > 11 ff 83 b5 22 09 14 40 8a 04 02 01 07
            10 ff 83 b5 32 > 11 ff 83 b5 32 09 0a 0b 0c
            10 ff 83 b5 23 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 24 > 11 ff 83 b5 24 00 00 00 00 00 00 00 00
            10 ff 83 b5 25 > 10 ff 8f 83 b5 03 00
            11 01 00 02 10 04 > 11 01 00 02 00 00 00
            11 01 00 03 10 00 > 11 01 00 03 07 00 00
            11 01 07 14 > 11 01 07 14 04 01
            11 01 07 05 > 11 01 07 05 32 14 00
            11 01 00 02 00 05 > 11 01 00 02 03
            11 01 03 03 > 11 01 03 03 1b
            11 01 03 14 00 > 11 01 03 14 'Wireless Mouse M
            11 01 03 15 10 > 11 01 03 15 'X Master 2S
            11 01 03 22 > 11 01 03 22 03
            10 02 81 0d 00 00 00 > 10 02 81 0d 64 47 34
            10 02 81 0d 00 00 00 > 10 02 81 0d 64 47 34
            11 03 00 03 10 04 > 10 03 8f 00 03 09 00
            10 ff 83 b5 41 > 11 ff 83 b5 41 04 'M705
            10 ff 83 b5 42 > 11 ff 83 b5 42 07 'MX Keys",
        );
        assert_eq!(readings.len(), 3);
        assert_eq!(said(&readings[0]), ("Logitech MX Master 2S", Some(50), Power::OnBattery, Trust::Steps));
        assert_eq!(said(&readings[1]), ("Logitech M705", Some(100), Power::OnBattery, Trust::Exact));
        // Asleep, with the name that the receiver keeps.
        assert_eq!(said(&readings[2]), ("Logitech MX Keys", None, Power::OnBattery, Trust::Exact));
        assert_eq!(readings.iter().map(|r| r.kind).collect::<Vec<_>>(), [Kind::Mouse, Kind::Mouse, Kind::Keyboard]);
        assert!(readings[0].id != readings[1].id && readings[1].id != readings[2].id);
    }

    #[test]
    fn a_bolt_receiver() {
        let readings = At(103, 0xc548, USUAL).scan(
            "
            10 ff 83 b5 51 > 11 ff 83 b5 51 41 78 b3 8d 76 0b 87
            10 ff 83 b5 52 > 11 ff 83 b5 52 22 42 b0 01 02 03 04
            10 ff 83 b5 53 > 11 ff 83 b5 53 62 37 b0 11 12 13 14
            10 ff 83 b5 54 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 55 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 56 > 10 ff 8f 83 b5 03 00
            11 01 00 02 10 04 > 10 01 8f 00 02 09 00
            11 02 00 03 10 04 > 11 02 00 03 09 00 05
            11 02 09 14 > 11 02 09 14 28 04 00
            11 02 00 05 00 05 > 11 02 00 05 03
            11 02 03 02 > 11 02 03 02 0b
            11 02 03 13 00 > 11 02 03 13 'MX Master 4
            11 02 03 24 > 11 02 03 24 03
            11 03 00 05 10 04 > 10 03 8f 00 05 04 00
            10 ff 83 b5 61 01 > 11 ff 83 b5 61 01 09 'MX KEYS S
            10 ff 83 b5 63 01 > 11 ff 83 b5 63 01 0e 'MX Anywhere 3
            10 ff 83 b5 63 02 > 11 ff 83 b5 63 02 'S",
        );
        assert_eq!(readings.len(), 3);
        assert_eq!((said(&readings[0]).0, readings[0].level, readings[0].kind), ("Logitech MX Keys S", None, Kind::Keyboard));
        assert_eq!(said(&readings[1]), ("Logitech MX Master 4", Some(40), Power::OnBattery, Trust::Exact));
        assert_eq!((said(&readings[2]).0, readings[2].level, readings[2].kind), ("Logitech MX Anywhere 3S", None, Kind::Mouse));
    }

    /// The same mouse, first on its receiver and then on its cable. The number of the receiver and the one
    /// of feature 0003 are the same.
    #[test]
    fn a_mouse_is_the_same_on_its_cable() {
        let list = "
            10 ff 83 b5 20 > 11 ff 83 b5 20 51 01 40 bd 00 00 02
            10 ff 83 b5 30 > 11 ff 83 b5 30 49 a0 f6 c0
            10 ff 83 b5 21 > 10 ff 8f 83 b5 03 00\n";
        // It says nothing, twice, and the receiver has no name for it.
        let receiver = At(104, 0xc54d, USUAL).scan(&format!(
            "{list}
            11 01 00 02 10 04 > -
            11 01 00 03 10 04 > -
            10 ff 83 b5 40 > 10 ff 8f 83 b5 03 00"
        ));
        assert_eq!(said(&receiver[0]), ("Logitech mouse", None, Power::OnBattery, Trust::Exact));
        let cable = At(105, 0xc0a8, USUAL).scan(
            "
            11 ff 00 02 10 04 > 11 ff 00 02 06 00 05
            11 ff 06 13 > 11 ff 06 13 62 08 01
            11 ff 00 04 00 03 > 11 ff 00 04 02
            11 ff 02 05 > 11 ff 02 05 01 49 a0 f6 c0 00 0c 40 bd c0 a8
            11 ff 00 02 00 05 > 11 ff 00 02 03
            11 ff 03 03 > 11 ff 03 03 12
            11 ff 03 14 00 > 11 ff 03 14 'PRO X2 SUPERSTRI
            11 ff 03 15 10 > 11 ff 03 15 'KE
            11 ff 03 22 > 11 ff 03 22 03",
        );
        assert_eq!(said(&cable[0]), ("Logitech PRO X2 SUPERSTRIKE", Some(98), Power::Charging, Trust::Exact));
        assert!(cable[0].wired);
        assert_eq!(cable[0].id, receiver[0].id);
        // Its number is not in the identity.
        assert!(!cable[0].id.contains("49a0f6c0"));
        // A cable that says nothing is nobody.
        assert!(At(106, 0xc094, USUAL).scan("11 ff 00 02 10 04 > -\n 11 ff 00 03 10 04 > -").is_empty());
    }

    #[test]
    fn a_device_that_wakes_up_with_the_first_question() {
        let readings = At(107, 0xc534, USUAL).scan(
            "
            10 ff 83 b5 20 > 11 ff 83 b5 20 00 00 40 23 00 00 01
            10 ff 83 b5 30 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 21 > 11 ff 83 b5 21 00 00 40 54 00 00 02
            10 ff 83 b5 31 > 10 ff 8f 83 b5 03 00
            11 01 00 02 10 04 > -
            11 02 00 03 10 04 > 10 02 8f 00 03 09 00
            11 01 00 04 10 04 > 11 01 00 02 05 > 11 01 00 04 00
            11 01 00 05 10 00 > 11 01 00 05 06
            11 01 06 12 > 11 01 06 12 04 01
            11 01 06 03 > 11 01 06 03 1e 14 00
            11 01 00 04 00 05 > 11 01 00 04 02
            11 01 02 05 > 11 01 02 05 13
            11 01 02 12 00 > 11 01 02 12 'Wireless Keyboar
            11 01 02 13 10 > 11 01 02 13 64 20 20
            11 01 02 24 > 11 01 02 24 00
            10 ff 83 b5 41 > 11 ff 83 b5 41 05 4d 31 38 35 20",
        );
        assert_eq!(said(&readings[0]), ("Logitech Wireless Keyboard", Some(30), Power::OnBattery, Trust::Steps));
        assert_eq!(said(&readings[1]).0, "Logitech M185");
        // This receiver does not give the numbers of the units.
        assert_eq!((readings[0].id.as_str(), readings[1].id.as_str()), ("046d:c534:4023", "046d:c534:4054"));
    }

    #[test]
    fn answers_for_others_are_ignored() {
        let readings = At(108, 0xc539, USUAL).scan(
            "
            10 ff 83 b5 20 > 11 ff 83 b5 03 4f 4c 52 01 01 01 07 > 11 ff 83 b5 30 5e 50 c0 67
                > 10 01 41 0c 02 7f 40 > 11 ff 83 b5 20 51 01 40 7f 00 00 02
            10 ff 83 b5 30 > 11 ff 83 b5 30 a1 a2 a3 a4
            11 01 00 02 10 04 > 11 01 00 0b 07 00 00 > 11 02 00 02 08 > 10 01 8f 00 0c 09 00 > 11 01 00 02 00
            11 01 00 03 10 00 > 11 01 00 03 00
            11 01 00 04 10 01 > 11 01 00 04 06 00 03
            11 01 06 05 > 11 01 06 00 0c 1c 00 > 11 01 06 05 0e e3 00
            11 01 00 02 00 05 > 11 01 ff 00 02 05 00
            10 ff 83 b5 40 > 11 ff 83 b5 40 05 'G Pro",
        );
        // 3811 mV. The name is the one of the receiver: the mouse did not want to give its own.
        assert_eq!(said(&readings[0]), ("Logitech G PRO Wireless", Some(50), Power::OnBattery, Trust::Voltage));
    }

    #[test]
    fn a_busy_device_is_asked_again() {
        let readings = At(109, 0xc53f, USUAL).scan(
            "
            10 ff 83 b5 20 > 10 ff 8f 83 b5 07 00
            10 ff 83 b5 20 > 11 ff 83 b5 20 51 01 40 74 00 00 02
            10 ff 83 b5 30 > 11 ff 83 b5 30 b1 b2 b3 b4
            11 01 00 02 10 04 > 11 01 ff 00 02 08 00
            11 01 00 02 10 04 > 11 01 00 02 00
            11 01 00 03 10 00 > 11 01 00 03 05
            11 01 05 14 > 11 01 05 14 0a 02
            11 01 05 05 > 11 01 05 05 5a 32 00
            11 01 00 02 00 05 > 11 01 00 02 00
            10 ff 83 b5 40 > 11 ff 83 b5 40 04 'G305",
        );
        // With ten levels it is a real percentage.
        assert_eq!(said(&readings[0]), ("Logitech G305", Some(90), Power::OnBattery, Trust::Exact));
    }

    #[test]
    fn the_receiver_without_a_list() {
        let receiver = At(110, 0xc54f, NEWEST);
        let first = receiver.scan(
            "
            11 01 00 02 10 04 > 11 01 00 02 06 00 05
            11 01 06 13 > 11 01 06 13 40 04 00
            11 01 00 04 00 03 > 11 01 00 04 02
            11 01 02 05 > 11 01 02 05 01 c1 c2 c3 c4
            11 01 00 02 00 05 > 11 01 00 02 03
            11 01 03 03 > 11 01 03 03 12
            11 01 03 14 00 > 11 01 03 14 'PRO X3 SUPERSTRI
            11 01 03 15 10 > 11 01 03 15 'KE
            11 01 03 22 > 11 01 03 22 03",
        );
        assert_eq!(said(&first[0]), ("Logitech PRO X3 SUPERSTRIKE", Some(64), Power::OnBattery, Trust::Exact));
        let off = receiver.scan("11 01 06 12 > -\n 11 01 06 13 > -");
        assert_eq!((said(&off[0]).0, off[0].level, &off[0].id), ("Logitech PRO X3 SUPERSTRIKE", None, &first[0].id));
        // Nobody was there since the start: there is nothing to say.
        assert!(At(111, 0xc54f, NEWEST).scan("11 01 00 02 10 04 > -\n 11 01 00 03 10 04 > -").is_empty());
    }

    #[test]
    fn an_old_receiver_with_an_old_mouse() {
        let readings = At(112, 0xc51a, USUAL).scan(
            "
            10 ff 83 b5 20 > 10 ff 8f 83 b5 02 00
            11 01 00 02 10 04 > 10 01 8f 00 02 01 00
            10 01 81 0d 00 00 00 > 10 01 8f 81 0d 02 00
            10 01 81 07 00 00 00 > 10 01 81 07 07 00 00
            10 01 81 07 00 00 00 > 10 01 81 07 07 00 00",
        );
        assert_eq!(said(&readings[0]), ("Logitech", Some(90), Power::OnBattery, Trust::Steps));
        // Asleep the next time: it stays, because it has already given a level.
        let asleep = At(112, 0xc51a, USUAL).scan(
            "
            10 ff 83 b5 20 > 10 ff 8f 83 b5 02 00
            10 01 81 07 00 00 00 > 10 01 8f 81 07 04 00",
        );
        assert_eq!((asleep[0].level, &asleep[0].id), (None, &readings[0].id));
        // One that never gave a level is not even remembered.
        let nobody = "
            10 ff 83 b5 20 > 10 ff 8f 83 b5 02 00
            11 01 00 02 10 04 > 10 01 8f 00 02 08 00";
        assert!(At(113, 0xc51a, USUAL).scan(nobody).is_empty());
    }

    #[test]
    fn a_receiver_that_is_not_in_the_list() {
        let readings = At(114, 0xc5aa, USUAL).scan(
            "
            10 ff 83 b5 20 > 11 ff 83 b5 20 51 01 41 aa 00 00 02
            10 ff 83 b5 30 > 11 ff 83 b5 30 d1 d2 d3 d4
            10 ff 83 b5 21 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 22 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 23 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 24 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 25 > 10 ff 8f 83 b5 03 00
            11 01 00 02 10 04 > 10 01 8f 00 02 09 00
            10 ff 83 b5 40 > 11 ff 83 b5 40 04 'G999",
        );
        assert_eq!((said(&readings[0]).0, readings[0].level, readings[0].certain), ("Logitech G999", None, false));
    }

    #[test]
    fn one_device_in_two_slots() {
        let readings = At(115, 0xc548, USUAL).scan(
            "
            10 ff 83 b5 51 > 11 ff 83 b5 51 62 34 b0 21 22 23 24
            10 ff 83 b5 52 > 11 ff 83 b5 52 22 34 b0 21 22 23 24
            10 ff 83 b5 53 > 11 ff 83 b5 53
            10 ff 83 b5 54 > 11 ff 83 b5 54
            10 ff 83 b5 55 > 11 ff 83 b5 55
            10 ff 83 b5 56 > 11 ff 83 b5 56
            11 01 00 02 10 04 > 10 01 8f 00 02 09 00
            11 02 00 03 10 04 > 11 02 00 03 08 00 03
            11 02 08 14 > 11 02 08 14 2d 04 00
            11 02 00 05 00 05 > 11 02 00 05 00
            10 ff 83 b5 61 01 > 11 ff 83 b5 61 01 0c 'MX Master 3S
            10 ff 83 b5 62 01 > 11 ff 83 b5 62 01 0c 'MX Master 3S",
        );
        assert_eq!(readings.len(), 1);
        assert_eq!(said(&readings[0]), ("Logitech MX Master 3S", Some(45), Power::OnBattery, Trust::Exact));
    }

    #[test]
    fn a_mouse_that_charges_keeps_its_last_level() {
        let list = "10 ff 83 b5 20 > 11 ff 83 b5 20 09 08 40 6f 04 02 08 07\n";
        let ask = |question: &str| At(116, 0xc52f, USUAL).scan(&format!("{list} {question}"));
        let used = ask("
            10 ff 83 b5 30 > 11 ff 83 b5 30 e1 e2 e3 e4
            11 01 00 02 10 04 > 11 01 00 02 00
            11 01 00 03 10 00 > 11 01 00 03 08 00 01
            11 01 08 14 > 11 01 08 14 04 01
            11 01 08 05 > 11 01 08 05 32 14 00
            11 01 00 02 00 05 > 11 01 00 02 00
            10 ff 83 b5 40 > 11 ff 83 b5 40 07 'MX Ergo");
        assert_eq!(said(&used[0]), ("Logitech MX Ergo", Some(50), Power::OnBattery, Trust::Steps));
        assert_eq!(used[0].kind, Kind::Mouse);
        let again = "11 01 00 03 00 05 > 11 01 00 03 00";
        let charging = ask(&format!("11 01 08 02 > 11 01 08 02 00 00 01\n {again}"));
        assert_eq!(said(&charging[0]), ("Logitech MX Ergo", Some(50), Power::Charging, Trust::Steps));
        let full = ask(&format!("11 01 08 02 > 11 01 08 02 00 00 03\n {again}"));
        assert_eq!(said(&full[0]), ("Logitech MX Ergo", Some(100), Power::Full, Trust::Exact));
    }

    /// Real conversation with a G733 at 3.584 V.
    #[test]
    fn a_headset_that_only_knows_its_voltage() {
        let first = At(117, 0x0afe, HEADSET).scan(
            "
            11 ff 00 02 1f 20 > 11 ff 00 0c 05 > 11 ff 00 02 08
            11 ff 08 03 > 11 ff 08 03 0e 00 01",
        );
        assert_eq!(said(&first[0]), ("Logitech G733", Some(4), Power::OnBattery, Trust::Voltage));
        assert_eq!((first[0].id.as_str(), first[0].kind), ("046d:0afe", Kind::Headset));
        // The receiver answers, but the headset is off. After an error it looks for the feature again.
        for off in ["11 ff 08 02 0e 00 00", "11 ff 08 02 00 00 0f", "11 ff ff 08 02 05"] {
            assert_eq!(At(117, 0x0afe, HEADSET).scan(&format!("11 ff 08 02 > {off}"))[0].level, None, "{off}");
        }
        let charging = At(117, 0x0afe, HEADSET).scan(
            "
            11 ff 00 02 1f 20 > 11 ff 00 02 08
            11 ff 08 03 > 11 ff 08 03 0f 9d 03",
        );
        assert_eq!(said(&charging[0]), ("Logitech G733", Some(80), Power::Charging, Trust::Voltage));
        // Not even the receiver answers.
        assert_eq!(At(118, 0x0ab5, HEADSET).scan("11 ff 00 02 > -\n 11 ff 00 03 > -")[0].level, None);
    }

    #[test]
    fn an_mx_vertical_is_known_by_its_model() {
        let receiver = At(119, 0xc52b, USUAL).scan(
            "
            10 ff 83 b5 20 > 11 ff 83 b5 20 09 08 40 7b 04 02 02 07
            10 ff 83 b5 30 > 11 ff 83 b5 30 87 a5 44 c3
            10 ff 83 b5 21 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 22 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 23 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 24 > 10 ff 8f 83 b5 03 00
            10 ff 83 b5 25 > 10 ff 8f 83 b5 03 00
            11 01 00 02 10 04 > 10 01 8f 00 02 09 00
            10 ff 83 b5 40 > 11 ff 83 b5 40 0b 'MX Vertical",
        );
        let cable = At(120, 0xc08a, USUAL).scan(
            "
            11 ff 00 02 10 04 > 11 ff 00 02 00
            11 ff 00 03 10 00 > 11 ff 00 03 08
            11 ff 08 14 > 11 ff 08 14 04 01
            11 ff 08 05 > 11 ff 08 05 00 00 01
            11 ff 00 02 00 05 > 11 ff 00 02 00",
        );
        assert_eq!((cable[0].id.as_str(), cable[0].id == receiver[0].id), ("046d:407b", true));
        assert_eq!(said(&cable[0]), ("Logitech MX Vertical", None, Power::Charging, Trust::Steps));
    }

    #[test]
    fn a_receiver_that_does_not_answer_keeps_its_devices() {
        let first = "
            10 ff 83 b5 20 > 11 ff 83 b5 20 51 01 40 86 00 00 02
            10 ff 83 b5 30 > 11 ff 83 b5 30 f1 f2 f3 f4
            11 01 00 02 10 04 > 10 01 8f 00 02 09 00
            10 ff 83 b5 40 > 11 ff 83 b5 40 04 'G703";
        let before = At(121, 0xc539, USUAL).scan(first);
        let after = At(121, 0xc539, USUAL).scan(
            "
            10 ff 83 b5 20 > -
            10 ff 83 b5 20 > -
            11 01 00 02 10 04 > -
            11 01 00 03 10 04 > -",
        );
        assert_eq!(before, after);
        let removed = "
            10 ff 83 b5 20 > 10 ff 8f 83 b5 03 00
            11 01 00 02 10 04 > 10 01 8f 00 02 08 00";
        assert!(At(121, 0xc539, USUAL).scan(removed).is_empty());
    }

    fn charge(level: impl Into<Option<u8>>, power: Power, trust: Trust) -> Result<Charge, No> {
        Ok(Charge { level: level.into(), power, trust })
    }

    #[test]
    fn levels_of_hidpp_20() {
        use {Power::*, Trust::*};
        assert_eq!(unified(&[0x17, 0x02, 0x00, 0x00]), charge(23, OnBattery, Exact)); // PRO X TKL
        assert_eq!(unified(&[0x62, 0x08, 0x02]), charge(98, Charging, Exact));
        assert_eq!(unified(&[0x64, 0x08, 0x03]), charge(100, Full, Exact));
        assert_eq!(unified(&[0x00, 0x08, 0x03]), charge(100, Full, Exact));
        for (step, level) in [(8, Some(90)), (4, Some(50)), (2, Some(20)), (1, Some(5)), (0, None)] {
            assert_eq!(unified(&[0, step, 0]), charge(level, OnBattery, Steps));
        }
        assert_eq!(unified(&[101, 8, 0]), Err(No::Refused));

        assert_eq!(status(&[0x5a, 0x32, 0x00], Steps), charge(90, OnBattery, Steps)); // G305
        assert_eq!(status(&[0x64, 0x32, 0x00], Steps), charge(100, OnBattery, Steps)); // MX Keys for Mac
        assert_eq!(status(&[0x00, 0x00, 0x01], Steps), charge(None, Charging, Steps)); // MX Master 3
        assert_eq!(status(&[0x00, 0x00, 0x03], Steps), charge(100, Full, Exact)); // MX Ergo
        assert_eq!(status(&[0x1e, 0x14, 0x04], Exact), charge(30, Charging, Exact));
        assert_eq!(status(&[0x00, 0x00, 0x06], Steps), charge(None, OnBattery, Steps));
        assert_eq!(status(&[0xff, 0x00, 0x00], Steps), Err(No::Refused));

        assert_eq!(voltage(&[0x0f, 0xf8, 0x00], 0x407c), charge(94, OnBattery, Voltage)); // G915 at 4088 mV
        assert_eq!(voltage(&[0x0f, 0xb9, 0x00], 0x408e), charge(85, OnBattery, Voltage)); // G915 TKL at 4025 mV
        assert_eq!(voltage(&[0x10, 0x68, 0x81], 0x407c), charge(100, Full, Exact));
        assert_eq!(voltage(&[0x0f, 0xf8, 0x82], 0x407c), voltage(&[0x0f, 0xf8, 0x00], 0x407c));
        assert!(matches!(voltage(&[0x0f, 0xf8, 0x90], 0x407c), Ok(Charge { level: Some(..80), power: Charging, .. })));
        assert_eq!(voltage(&[0x00, 0x00, 0x00], 0x407c), Err(No::Refused));
        assert_eq!(headset_voltage(&[0x10, 0x00, 0x07], 0x0a87), charge(100, Full, Exact));
        assert_eq!(headset_voltage(&[0x0f, 0x00, 0x02], 0x0a87), Err(No::Away));
    }

    #[test]
    fn levels_of_hidpp_10() {
        use {Power::*, Trust::*};
        assert_eq!(register_0d(&[0x64, 0x64, 0x30]), charge(100, OnBattery, Exact)); // Anywhere MX
        assert_eq!(register_0d(&[0x0a, 0x00, 0x5f]), charge(10, Charging, Exact));
        assert_eq!(register_0d(&[0x64, 0x00, 0x90]), charge(100, Full, Exact));
        assert_eq!(register_0d(&[0x65, 0x00, 0x30]), Err(No::Refused));
        assert_eq!(register_0d(&[0x64, 0x47, 0x34]), charge(100, OnBattery, Exact)); // M705
        assert_eq!(register_07(&[0x07, 0x00, 0x00]), charge(90, OnBattery, Steps)); // Performance MX and MK700
        assert_eq!(register_07(&[0x03, 0x00, 0x00]), charge(20, OnBattery, Steps)); // K800
        assert_eq!(register_07(&[0x00, 0x00, 0x00]), charge(0, OnBattery, Steps));
        assert_eq!(register_07(&[0x05, 0x25, 0x00]), charge(50, Charging, Steps));
        assert_eq!(register_07(&[0x00, 0x21, 0x00]), charge(None, Charging, Steps));
        assert_eq!(register_07(&[0x07, 0x22, 0x00]), charge(100, Full, Steps));
        assert_eq!(register_07(&[0x30, 0x00, 0x00]), Err(No::Refused));
    }

    /// Whatever arrives, it must not stop the program.
    #[test]
    fn broken_answers() {
        for length in 0..20 {
            for filling in 0..=255u8 {
                let data = vec![filling; length];
                _ = (unified(&data), status(&data, Trust::Steps), voltage(&data, 0), headset_voltage(&data, 0));
                _ = (register_0d(&data), register_07(&data), unit_id(&data), readable(&data, filling));
            }
        }
    }

    #[test]
    fn names_are_the_ones_of_the_shop() {
        let device = fake::device_with(LOGITECH, 0xc52b, USUAL, &[]);
        for (inside, name) in [
            ("G502 LIGHTSPEED Wireless Gaming Mouse", "Logitech G502 LIGHTSPEED"),
            ("G903 LIGHTSPEED Wireless Gaming Mouse w/ HERO", "Logitech G903 LIGHTSPEED"),
            ("G305 Lightspeed Wireless Gaming Mouse", "Logitech G305 LIGHTSPEED"),
            ("G915 WIRELESS RGB MECHANICAL GAMING KEYBOARD", "Logitech G915"),
            ("G915 KEYBOARD", "Logitech G915"),
            ("G515 LS TKL", "Logitech G515 LIGHTSPEED TKL"),
            ("PRO X Wireless Gaming Mouse", "Logitech PRO X SUPERLIGHT"),
            ("PRO X 2", "Logitech PRO X SUPERLIGHT 2"),
            ("PRO X2 SUPERSTRIKE", "Logitech PRO X2 SUPERSTRIKE"),
            ("G Pro Wireless Gaming Mouse", "Logitech G PRO Wireless"),
            ("Wireless Mobile Mouse MX Anywhere 2S", "Logitech MX Anywhere 2S"),
            ("MX Vertical Advanced Ergonomic Mouse", "Logitech MX Vertical"),
            ("MX Ergo Multi-Device Trackball ", "Logitech MX Ergo"),
            ("MX MCHNCL M", "Logitech MX Mechanical Mini"),
            ("MX Mechanical Mini", "Logitech MX Mechanical Mini"),
            ("K780 Multi-Device Wireless Keyboard", "Logitech K780"),
            ("Wireless Touch Keyboard K400 Plus", "Logitech K400 Plus"),
            ("Zone Touch Mouse T400", "Logitech Zone Touch Mouse T400"),
            ("POP Mouse", "Logitech POP Mouse"),
            ("Wireless Mouse Dell WM514", "Dell WM514"),
            ("Wireless Keyboard  ", "Logitech Wireless Keyboard"),
        ] {
            assert_eq!(title(&device, inside), name);
        }
        assert_eq!(readable(b"G915 KEYBOARD\xff\x00\x00", 14).as_deref(), Some("G915 KEYBOARD"));
        assert_eq!(readable(b"\x00\x00", 2), None);
    }

    #[test]
    fn only_what_is_known_is_asked() {
        let supported = |product: u16, all: &[Caps]| (DRIVER.supports)(&fake::device_with(LOGITECH, product, all, &[]));
        // HID++ but no battery: G203, G102, G PRO, four G502, G600, G815, the G PRO keyboard and a G920 wheel.
        for wired in [0xc084, 0xc092, 0xc085, 0xc08c, 0xc07d, 0xc332, 0xc08b, 0xc099, 0xc24a, 0xc33f, 0xc339, 0xc262] {
            assert!(!supported(wired, USUAL), "{wired:04x}");
        }
        // PRO and PRO X with a cable, and the G633 and G635, which are not wireless either.
        for wired in [0x0aa7, 0x0aaa, 0x0a5c, 0x0a89] {
            assert!(!supported(wired, HEADSET), "{wired:04x}");
        }
        // One of the two collections is missing, or is not the one we know.
        assert!(!supported(0xc547, &USUAL[..1]));
        assert!(!supported(0xc547, &USUAL[1..]));
        assert!(!supported(0x0afe, USUAL));
        assert!(!supported(0x0afe, &[Caps { page: 0x000c, ..HEADSET[0] }]));
        assert!(!supported(0x0aba, &[caps(0xff00, 0x0001, 64)]));
        // Windows gives the level of what is connected by Bluetooth.
        let mut mouse = fake::device_with(LOGITECH, 0xc547, USUAL, &[]);
        assert!((DRIVER.supports)(&mouse));
        mouse.bus = Bus::Bluetooth;
        assert!(!(DRIVER.supports)(&mouse));
        mouse.bus = Bus::Virtual;
        assert!(!(DRIVER.supports)(&mouse));
        assert!((DRIVER.supports)(&fake::device_with(LENOVO, 0x6042, USUAL, &[])));
        assert!(!(DRIVER.supports)(&fake::device_with(LENOVO, 0xc547, USUAL, &[])));
    }

    #[test]
    fn no_product_is_listed_twice() {
        let mut all: Vec<u16> = RECEIVERS.iter().map(|r| r.1).chain(CABLES.iter().chain(HEADSETS).map(|m| m.product)).collect();
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count);
        assert!(CABLES.iter().chain(HEADSETS).all(|m| m.name.starts_with("Logitech ")));
    }
}
