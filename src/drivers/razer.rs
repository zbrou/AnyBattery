//! Razer mice, keyboards, docks and headsets.
//!
//! Mice and keyboards have shared one protocol for more than ten years: a question is a feature
//! report of 90 bytes, and its answer is read back from the same report. A number in it, called
//! tag here, says who has to answer. With a wrong one nobody does, so each product brings its
//! own. A receiver may hold a mouse and a keyboard, and a dock has nothing but what is paired to
//! it: both can say what they hold. The headsets speak in other ways, explained next to their code.
//!
//! Sources of the numbers, the tags and the bytes:
//! - <https://github.com/openrazer/openrazer>: `driver/razermouse_driver.c`, `driver/razerkbd_driver.c`, issues
//!   1280 and 1892, pull requests 2700, 2794, 2817, 2888, 2899, 2904, 2925, 2949, 2959, 2974, 2975, 3027 and 3030
//! - <https://github.com/CalcProgrammer1/OpenRGB>: the collections that Windows shows
//! - <https://github.com/HeyOkay/HaloBattery>, <https://github.com/krisgfx9/Wireless-Device-Battery-Monitor>,
//!   <https://github.com/qu1ncky/BatteryTray>, <https://github.com/xzeldon/razer-battery-report>: the same readings
//!   on Windows, with reports of their users
//! - <https://github.com/hyperflux-next/hyperflux-next-v2>: receivers with a mouse and a keyboard
//! - <https://github.com/gh123man/OpenSnek>: captures of several mice
//! - <https://github.com/RGBLizard/razer-kraken-v4-pro-linux>, <https://github.com/havioo/scythe>,
//!   <https://github.com/Modzeleczek/RazerNariBatteryLevel>: headsets

use super::{Driver, id_of};
use crate::hid::{self, Access, Bus, Caps, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading, Trust};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "razer", supports, read };

const RAZER: u16 = 0x1532;

fn supports(device: &HidDevice) -> bool {
    // Through Bluetooth it is Windows who gives the level.
    device.vendor == RAZER
        && device.bus == Bus::Usb
        && match device.product {
            0x054e | 0x0550 | 0x0552 => device.has(|c| barracuda_channel(device.product, c)),
            _ => match headset(device.product) {
                Some(headset) => device.has(|c| headset.speaks_on(c)),
                None => (find(device.product).is_some() || HUBS.contains(&device.product)) && device.has(is_control),
            },
        }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    if matches!(device.product, 0x054e | 0x0550 | 0x0552) {
        return vec![barracuda(device)];
    }
    if let Some(headset) = headset(device.product) {
        return vec![listen(device, headset)];
    }
    let own = find(device.product);
    let wired = own.is_some_and(|p| p.cable == device.product);
    let Some(mut port) = open(device, own, wired) else { return own.map(|p| p.reading(wired)).into_iter().collect() };
    let port = &mut *port;
    // The only documented requests on these two receivers are the direct battery queries.
    let slots = if wired || matches!(device.product, 0x02b4 | 0x02f5) { Vec::new() } else { paired(port, device, own) };
    let mut readings = Vec::new();
    if let (Some(own), true) = (own, slots.is_empty()) {
        readings.push(own.ask(port, if wired { own.tags.1 } else { own.tags.0 }, wired));
    }
    for slot in slots {
        // The flag can be late, so the device that belongs to this receiver is asked anyway.
        readings.push(if slot.here || slot.product.wireless == device.product {
            // A question to the keyboard gets lost when it comes right after one to the mouse.
            port.pause(ms(10));
            slot.product.ask(port, slot.tag, false)
        } else {
            // It may be long gone: it is shown if it has ever been here.
            slot.product.reading(false).unsure()
        });
    }
    leave_to_others(port, device, &mut readings);
    readings
}

const fn ms(time: u64) -> Duration {
    Duration::from_millis(time)
}

fn xor(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, byte| sum ^ byte)
}

/// A level with its power, if it can be true. Zero without a charger is what a receiver says
/// before it hears from the device, and 255 is what it says of a headset that is off.
fn state(level: u8, charging: bool) -> Option<(u8, Power)> {
    match (level, charging) {
        (0, false) | (101.., _) => None,
        (100, true) => Some((level, Power::Full)),
        (_, true) => Some((level, Power::Charging)),
        (_, false) => Some((level, Power::OnBattery)),
    }
}

/// What was learnt from each device in earlier scans.
struct Memory<T>(Mutex<Vec<(u32, u16, T)>>);

impl<T: Clone> Memory<T> {
    const fn new() -> Self {
        Memory(Mutex::new(Vec::new()))
    }

    fn get(&self, device: &HidDevice) -> Option<T> {
        let all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.iter()
            .find(|(place, product, _)| (*place, *product) == (device.place, device.product))
            .map(|(_, _, known)| known.clone())
    }

    fn set(&self, device: &HidDevice, known: T) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|(place, product, _)| (*place, *product) != (device.place, device.product));
        all.push((device.place, device.product, known));
    }

    fn any(&self, test: impl Fn(u16, &T) -> bool) -> bool {
        let all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.iter().any(|(_, product, known)| test(*product, known))
    }
}

// ---- Questions through a feature report ----

/// Layout and pace of the report. Two kinds of headsets use it with another number and length.
struct Shape {
    report: u8,
    length: usize,
    /// Time until the first reading, time between readings and how many of them.
    wait: Duration,
    step: Duration,
    reads: u32,
}

const NORMAL: Shape = Shape { report: 0, length: 91, wait: ms(8), step: ms(8), reads: 30 };
/// For the ones that always get the same question: the answer of the last time may still be there.
const ALONE: Shape = Shape { wait: ms(60), reads: 24, ..NORMAL };
/// OpenRazer gives these 400 ms.
const SLOW: Shape = Shape { wait: ms(400), step: ms(20), reads: 10, ..NORMAL };

/// Class and command of the questions.
const LEVEL: [u8; 2] = [0x07, 0x80];
const CHARGING: [u8; 2] = [0x07, 0x84];
const PAIRED: [u8; 2] = [0x00, 0xbf];

enum Answer {
    Values(Vec<u8>),
    /// It does not know this question.
    Unknown,
    /// Asleep, off, out of reach, or covered by another program.
    Nothing,
}

/// Ask for `size` values, with `first` in the place of the first one, and read until the answer comes.
///
/// There is only one report, so it may hold an answer to Synapse, the program of Razer, instead of
/// ours. A receiver says "busy" while it passes the question on, and hears nothing else meanwhile.
fn ask(port: &mut dyn Port, shape: &Shape, tag: u8, [class, command]: [u8; 2], size: u8, first: u8) -> Answer {
    let end = shape.length - 2;
    let mut question = vec![0; shape.length];
    for (at, byte) in [(0, shape.report), (2, tag), (6, size), (7, class), (8, command), (9, first)] {
        question[at] = byte;
    }
    question[end] = xor(&question[3..end]);
    let (mut reads, mut asleep) = (shape.reads, false);
    for last in [false, false, true] {
        if reads == 0 || !port.set_feature(&question) {
            return Answer::Nothing;
        }
        // One may be the answer to an older question, still there. Two mean that ours was covered.
        let (mut strangers, mut wait, mut waited) = (0, shape.wait, Duration::ZERO);
        while reads > 0 && (strangers < 2 || last) {
            reads -= 1;
            port.pause(wait);
            waited += wait;
            wait = shape.step;
            let Some(answer) = port.get_feature(shape.report).filter(|a| a.len() > end) else { continue };
            let ours = answer[2..6] == [tag, 0, 0, 0] && answer[7..9] == [class, command];
            // The Viper V4 Pro was seen to leave the sum of the question.
            let sound = [xor(&answer[3..end]), question[end]].contains(&answer[end]);
            match answer[1] {
                0 if ours => {}
                1 => {}
                2 if ours && sound => return Answer::Values(answer[9..end].to_vec()),
                5 if ours => return Answer::Unknown,
                // Failed, or nobody there. It can be old too, and a device that is awake may say it once.
                3 | 4 if ours && waited < ms(60) => {}
                3 | 4 if ours => {
                    if asleep {
                        return Answer::Nothing;
                    }
                    asleep = true;
                    port.pause(ms(40));
                    break;
                }
                _ => strangers += 1,
            }
        }
    }
    Answer::Nothing
}

/// The questions about the battery bring their value in second place.
fn value(port: &mut dyn Port, shape: &Shape, tag: u8, question: [u8; 2]) -> Option<u8> {
    match ask(port, shape, tag, question, 2, 0) {
        Answer::Values(values) => values.get(1).copied(),
        _ => None,
    }
}

// ---- Mice and keyboards ----

/// A mouse or a keyboard with a battery.
#[derive(Clone, Copy)]
struct Product {
    /// Its number through the receiver. Zero if it has none of its own.
    wireless: u16,
    /// Its number on the cable. Zero if it has none.
    cable: u16,
    kind: Kind,
    name: &'static str,
    /// Tags it answers to, through the receiver and on the cable.
    tags: (u8, u8),
    /// USB interfaces with the report, in the receiver and on the cable.
    interfaces: (u8, u8),
    /// Its receiver takes its time, and is older than the ones with several devices.
    slow: bool,
    /// It has no charger, so there is nothing to ask about it.
    cells: bool,
    /// Nobody has told of reading it yet: it is shown once it has given a level.
    unseen: bool,
}

const fn mouse(wireless: u16, cable: u16, name: &'static str) -> Product {
    let (tags, interfaces) = ((0x1f, 0x1f), (0, 0));
    Product { wireless, cable, kind: Kind::Mouse, name, tags, interfaces, slow: false, cells: false, unseen: false }
}

const fn keyboard(wireless: u16, cable: u16, name: &'static str, interfaces: (u8, u8)) -> Product {
    Product { kind: Kind::Keyboard, tags: (0x9f, 0x1f), interfaces, ..mouse(wireless, cable, name) }
}

impl Product {
    const fn tags(self, wireless: u8, cable: u8) -> Self {
        Product { tags: (wireless, cable), ..self }
    }

    const fn on(self, wireless: u8, cable: u8) -> Self {
        Product { interfaces: (wireless, cable), ..self }
    }

    const fn slow(self) -> Self {
        Product { slow: true, ..self }
    }

    const fn cells(self) -> Self {
        Product { cells: true, ..self }
    }

    const fn unseen(self) -> Self {
        Product { unseen: true, ..self }
    }

    fn reading(&self, wired: bool) -> Reading {
        let number = if self.wireless == 0 { self.cable } else { self.wireless };
        let reading = Reading::new(id_of(RAZER, number), self.name, self.kind).wired(wired);
        if self.unseen { reading.unsure() } else { reading }
    }

    fn ask(&self, port: &mut dyn Port, tag: u8, wired: bool) -> Reading {
        let reading = self.reading(wired);
        let shape = if self.slow {
            &SLOW
        } else if self.cells {
            &ALONE
        } else {
            &NORMAL
        };
        let Some(raw) = value(port, shape, tag, LEVEL) else { return reading };
        let level = ((raw as u16 * 100 + 127) / 255) as u8;
        // It is 1 on the cable and 6 on a charging mat. On the cable, some say 0 when they are full.
        let charging = !self.cells && value(port, shape, tag, CHARGING).map_or(wired, |v| v != 0) || wired && level == 100;
        match state(if raw > 0 { level.max(1) } else { 0 }, charging) {
            Some((level, power)) => reading.level(level).power(power),
            None => reading,
        }
    }
}

/// Number of the receiver, number of the cable and name.
const PRODUCTS: &[Product] = &[
    mouse(0x001f, 0, "Razer Naga Epic").tags(0xff, 0xff),
    mouse(0x0025, 0x0024, "Razer Mamba (2012)").tags(0xff, 0xff),
    mouse(0x003f, 0x003e, "Razer Naga Epic Chroma").tags(0xff, 0xff),
    mouse(0x0045, 0x0044, "Razer Mamba (2015)").tags(0xff, 0xff),
    mouse(0x005a, 0x0059, "Razer Lancehead").tags(0x3f, 0x3f),
    mouse(0x0062, 0, "Razer Atheris").slow().cells(),
    mouse(0x006f, 0x0070, "Razer Lancehead Wireless"),
    mouse(0x0072, 0x0073, "Razer Mamba Wireless").tags(0x3f, 0x3f),
    mouse(0x0077, 0x0080, "Razer Pro Click"),
    mouse(0x007b, 0x007a, "Razer Viper Ultimate").tags(0xff, 0xff),
    mouse(0x007d, 0x007c, "Razer DeathAdder V2 Pro").tags(0x3f, 0x3f),
    mouse(0x0083, 0, "Razer Basilisk X HyperSpeed").tags(0xff, 0xff).cells(),
    mouse(0x0088, 0x0086, "Razer Basilisk Ultimate"),
    mouse(0x0090, 0x008f, "Razer Naga Pro"),
    mouse(0x0094, 0, "Razer Orochi V2").slow().cells(),
    mouse(0x009a, 0, "Razer Pro Click Mini"),
    mouse(0x009c, 0, "Razer DeathAdder V2 X HyperSpeed").cells(),
    mouse(0x009f, 0x009e, "Razer Viper Mini Signature Edition"),
    mouse(0x00a6, 0x00a5, "Razer Viper V2 Pro"),
    mouse(0x00a8, 0x00a7, "Razer Naga V2 Pro"),
    mouse(0x00ab, 0x00aa, "Razer Basilisk V3 Pro"),
    mouse(0x00b0, 0x00af, "Razer Cobra Pro"),
    mouse(0x00b3, 0, "Razer HyperPolling Wireless Dongle"),
    mouse(0x00b4, 0, "Razer Naga V2 HyperSpeed").cells(),
    mouse(0x00b7, 0x00b6, "Razer DeathAdder V3 Pro"),
    mouse(0x00b8, 0, "Razer Viper V3 HyperSpeed").cells(),
    mouse(0x00b9, 0, "Razer Basilisk V3 X HyperSpeed").cells(),
    mouse(0x00bf, 0x00be, "Razer DeathAdder V4 Pro"),
    mouse(0x00c1, 0x00c0, "Razer Viper V3 Pro"),
    mouse(0x00c3, 0x00c2, "Razer DeathAdder V3 Pro"),
    mouse(0x00c5, 0x00c4, "Razer DeathAdder V3 HyperSpeed"),
    mouse(0x00c8, 0x00c7, "Razer Pro Click V2 Vertical Edition"),
    mouse(0x00cd, 0x00cc, "Razer Basilisk V3 Pro 35K"),
    mouse(0x00d1, 0x00d0, "Razer Pro Click V2"),
    mouse(0x00d4, 0x00d3, "Razer Basilisk Mobile"),
    mouse(0x00d7, 0x00d6, "Razer Basilisk V3 Pro 35K Phantom Green Edition"),
    mouse(0x00db, 0x00da, "Razer Cobra HyperSpeed"),
    mouse(0x00df, 0x00de, "Razer Viper V3 Pro SE"),
    mouse(0x00e0, 0, "Razer Orochi V2 (2026)").slow().cells(),
    mouse(0x00e3, 0x00e2, "Razer Basilisk V4 Pro").on(3, 3),
    mouse(0x00e6, 0x00e5, "Razer Viper V4 Pro").on(3, 3),
    mouse(0x00e8, 0x00e7, "Razer Naga V3 Pro").on(3, 0),
    mouse(0x00ea, 0x00eb, "Razer Basilisk V4 HyperSpeed").on(3, 3),
    mouse(0x00f0, 0x00ef, "Razer DeathAdder V4 Pro Carbon Fiber Edition").unseen(),
    mouse(0xb005, 0, "Razer Viper V4 HyperSpeed").unseen(),
    mouse(0xb007, 0, "Razer DeathAdder V4 HyperSpeed").unseen(),
    mouse(0xb00b, 0xb00a, "Razer Basilisk V3 Pro 35K Xbox 25 Anniversary Edition").unseen(),
    keyboard(0x025c, 0x025a, "Razer BlackWidow V3 Pro", (2, 2)).tags(0x9f, 0x3f),
    keyboard(0x0271, 0x0258, "Razer BlackWidow V3 Mini HyperSpeed", (3, 3)),
    keyboard(0x027b, 0x0277, "Razer Pro Type Ultra", (2, 2)),
    keyboard(0x0290, 0x0292, "Razer DeathStalker V2 Pro", (2, 3)),
    keyboard(0x0296, 0x0298, "Razer DeathStalker V2 Pro Tenkeyless", (2, 3)),
    keyboard(0x02ba, 0x02b9, "Razer BlackWidow V4 Mini HyperSpeed", (3, 3)),
    keyboard(0x02c2, 0x02c4, "Razer Pro Type Ergo", (2, 3)),
    keyboard(0x02c9, 0x02cc, "Razer BlackWidow V4 Low-Profile HyperSpeed", (2, 3)),
    keyboard(0x02d2, 0x02d4, "Razer BlackWidow V4 Low-Profile Tenkeyless HyperSpeed", (2, 3)),
    keyboard(0x02d5, 0x02d7, "Razer BlackWidow V4 Tenkeyless HyperSpeed", (2, 3)),
    keyboard(0x02da, 0x02cd, "Razer Joro", (3, 3)),
    // https://github.com/battery-hub/battery-hub/blob/3dbfdd419c2f8f877d85603d7d1a8f5566bf86b4/src/main/hid/drivers/razer-devices.js#L102-L114
    // No preferred interface documented. Try the first control collection, as for a mouse.
    keyboard(0x02b4, 0x02b3, "Razer BlackWidow V4 Pro 75%", (0, 0)).unseen(),
    keyboard(0x02f5, 0x02f4, "Razer Reclusa Mini", (0, 0)).unseen(),
    // Both live behind the receiver 0904.
    mouse(0, 0x0075, "Razer Turret for Xbox One (mouse)"),
    keyboard(0, 0x023e, "Razer Turret for Xbox One (keyboard)", (2, 2)),
];

fn find(number: u16) -> Option<&'static Product> {
    PRODUCTS.iter().find(|p| number != 0 && (p.wireless == number || p.cable == number))
}

const LENGTH: u16 = NORMAL.length as u16;

/// The collection with the report: a mouse, media keys that never send anything, or the odd
/// number 3 that OpenRGB found in the Naga V3 Pro.
fn is_control(collection: &Collection) -> bool {
    let Caps { page, usage, feature, .. } = collection.caps;
    feature == LENGTH && matches!((page, usage), (0x0001, 0x0002 | 0x0003) | (0x000c, 0x0001))
}

fn open(device: &HidDevice, own: Option<&Product>, wired: bool) -> Option<Box<dyn Port>> {
    let interface = own.map_or(0, |p| if wired { p.interfaces.1 } else { p.interfaces.0 });
    device
        .open(Access::Features, |c| is_control(c) && c.interface == Some(interface))
        .or_else(|| device.open(Access::Features, is_control))
}

// ---- Receivers with several devices ----

const TURRET: u16 = 0x0904;

/// Mouse Dock Pro, HyperFlux V2, Mouse Dock V2 Pro and the receiver of the Turret. They have no battery.
const HUBS: &[u16] = &[0x00a4, 0x00cf, 0x00f1, TURRET];

/// A device paired to a receiver.
#[derive(Clone, Copy)]
struct Slot {
    product: Product,
    tag: u8,
    /// Connected through this receiver now.
    here: bool,
}

/// The last list of each receiver, or none if it does not know the question.
static LISTS: Memory<Option<Vec<Slot>>> = Memory::new();

fn paired(port: &mut dyn Port, device: &HidDevice, own: Option<&Product>) -> Vec<Slot> {
    if device.product == TURRET {
        let slot = |number, tag| find(number).map(|p| Slot { product: *p, tag, here: true });
        return [slot(0x0075, 0x1f), slot(0x023e, 0xff)].into_iter().flatten().collect();
    }
    // The first receivers hold one device and use other tags.
    if own.is_some_and(|p| p.slow || !matches!(p.tags.0, 0x1f | 0x9f)) {
        return Vec::new();
    }
    let before = LISTS.get(device);
    if matches!(before, Some(None)) {
        return Vec::new();
    }
    // The receiver answers this one by itself, also while its devices sleep.
    let (tag, size) = if own.is_some() { (0x1f, 0x31) } else { (0x3f, 0x1f) };
    let list = match ask(port, &NORMAL, tag, PAIRED, size, 0) {
        Answer::Values(values) => slots(&values).filter(|l| own.is_none() || is_sound(l, device.product)),
        Answer::Unknown => None,
        // One lost answer must not make a device disappear.
        Answer::Nothing => {
            let last = before.flatten().unwrap_or_default();
            return last.into_iter().map(|slot| Slot { here: true, ..slot }).collect();
        }
    };
    LISTS.set(device, list.clone());
    list.unwrap_or_default()
}

/// How many places there are and, for each one, whether its device is connected and its number.
fn slots(list: &[u8]) -> Option<Vec<Slot>> {
    let (&places, rest) = list.split_first()?;
    let slot = |(at, [here, high, low]): (usize, &[u8; 3])| {
        let number = u16::from_be_bytes([*high, *low]);
        // Keyboards are 02xx. The newest numbers do not tell, but the keyboard goes second.
        let is_keyboard = *high == 0x02 || *high != 0 && at == 1;
        let stranger = if is_keyboard { keyboard(number, 0, "Razer keyboard", (0, 0)) } else { mouse(number, 0, "Razer mouse") };
        let product = find(number).copied().unwrap_or(stranger.unseen());
        let tag = if product.kind == Kind::Keyboard { 0x9f } else { 0x1f };
        (!matches!(number, 0 | 0xffff)).then_some(Slot { product, tag, here: *here == 1 })
    };
    let filled = rest.as_chunks().0.iter().take(places.into()).enumerate().filter_map(slot);
    (1..=4).contains(&places).then(|| filled.collect())
}

/// Receivers that never heard of the question could answer anything: believe what makes sense.
fn is_sound(list: &[Slot], own: u16) -> bool {
    list.iter().any(|slot| slot.product.wireless == own) || list.iter().all(|slot| find(slot.product.wireless).is_some())
}

/// Who gave a level through each receiver, and when.
static ANSWERED: Memory<(Instant, Vec<String>)> = Memory::new();

/// A mouse can be known to its receiver and to a dock. Where it is not, it looks as if it were off:
/// forget that reading when it has just answered through the other one. Two receivers of the same
/// model are two mice.
fn leave_to_others(port: &mut dyn Port, device: &HidDevice, readings: &mut Vec<Reading>) {
    let answered = readings.iter().filter(|r| r.level.is_some()).map(|r| r.id.clone()).collect();
    ANSWERED.set(device, (Instant::now(), answered));
    if readings.iter().any(|r| r.level.is_none()) {
        port.pause(ms(150)); // all of them are asked at the same time
        readings.retain(|r| {
            let now = |when: &Instant| when.elapsed() < Duration::from_secs(2);
            r.level.is_some() || !ANSWERED.any(|other, (when, ids)| other != device.product && now(when) && ids.contains(&r.id))
        });
    }
}

// ---- Headsets ----

/// How a headset is asked. Each way is explained in its function.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Frames,
    /// Frames with a number that has to change.
    Numbered,
    /// Frames, but not often: the link breaks when it is asked every few seconds.
    Shy,
    Short,
    Buds,
    Steps,
}

struct Headset {
    wireless: u16,
    /// Zero if it has none, or if nobody has read it there.
    cable: u16,
    name: &'static str,
    way: Way,
    /// Where a frame goes on the cable: 0 to the device itself, 80 to the headset behind it.
    cable_route: u8,
    unseen: bool,
}

const fn audio(way: Way, wireless: u16, cable: u16, name: &'static str) -> Headset {
    Headset { wireless, cable, name, way, cable_route: 0, unseen: false }
}

impl Headset {
    const fn relayed(self) -> Self {
        Headset { cable_route: RELAY, ..self }
    }

    const fn unseen(self) -> Self {
        Headset { unseen: true, ..self }
    }

    fn speaks_on(&self, collection: &Collection) -> bool {
        let Caps { page, usage, input, output, feature } = collection.caps;
        usage == 1
            && match self.way {
                Way::Frames | Way::Numbered | Way::Shy => {
                    (input, output) == (64, 64) && (page == 0xff14 || page == 0xff00 && self.wireless == KRAKEN_V4_PRO)
                }
                Way::Short => page == 0xff82 && feature == 64,
                Way::Buds => page == 0xff82 && feature >= 64,
                Way::Steps => page == 0xff00 && feature == 64,
            }
    }
}

const KRAKEN_V4_PRO: u16 = 0x0568;

const HEADSETS: &[Headset] = &[
    audio(Way::Numbered, 0x0565, 0x056e, "Razer BlackShark V2 HyperSpeed"),
    audio(Way::Frames, 0x056c, 0x056b, "Razer Kraken V4"),
    audio(Way::Frames, KRAKEN_V4_PRO, 0x0567, "Razer Kraken V4 Pro"),
    audio(Way::Frames, 0x0574, 0, "Razer Barracuda X Chroma"),
    audio(Way::Frames, 0x0588, 0x0587, "Razer Kraken Kitty V3 Pro").unseen(),
    audio(Way::Shy, 0x057a, 0x0579, "Razer BlackShark V3"),
    audio(Way::Shy, 0x0577, 0x0576, "Razer BlackShark V3 Pro").relayed(),
    audio(Way::Shy, 0x0a58, 0x0a51, "Razer BlackShark V3 for Xbox").unseen(),
    audio(Way::Shy, 0x0a55, 0x0a4e, "Razer BlackShark V3 Pro for Xbox").relayed(),
    audio(Way::Shy, 0x101e, 0x101f, "Razer BlackShark V3 for PlayStation").unseen(),
    audio(Way::Shy, 0x101b, 0x101c, "Razer BlackShark V3 Pro for PlayStation").relayed().unseen(),
    audio(Way::Short, 0x057d, 0x057c, "Razer BlackShark V3 X HyperSpeed"),
    audio(Way::Short, 0x0a5b, 0, "Razer BlackShark V3 X HyperSpeed for Xbox"),
    audio(Way::Short, 0x1021, 0x1022, "Razer BlackShark V3 X HyperSpeed for PlayStation").unseen(),
    audio(Way::Buds, 0x0a64, 0, "Razer Hammerhead V3 X HyperSpeed"),
    // https://github.com/battery-hub/battery-hub/blob/3dbfdd419c2f8f877d85603d7d1a8f5566bf86b4/src/main/hid/drivers/table.js#L2584-L2617
    // The cable number 05b3 has conflicting identifications.
    audio(Way::Short, 0x05b2, 0, "Razer Barracuda V2 X").unseen(),
    audio(Way::Buds, 0x0a61, 0, "Razer Hammerhead V3 HyperSpeed").unseen(),
    audio(Way::Buds, 0x0a68, 0, "Razer Hammerhead V3 HyperSpeed for Xbox").unseen(),
    audio(Way::Buds, 0x0a6c, 0, "Razer Hammerhead V3 HyperSpeed for PlayStation").unseen(),
    audio(Way::Buds, 0x0a81, 0, "Razer Hammerhead V3 HyperSpeed Kuromi Edition").unseen(),
    audio(Way::Steps, 0x0528, 0, "Razer BlackShark V2 Pro (2020)"),
    audio(Way::Steps, 0x0536, 0, "Razer Barracuda X (2021)"),
    audio(Way::Steps, 0x051c, 0, "Razer Nari"),
    audio(Way::Steps, 0x051a, 0, "Razer Nari Ultimate").unseen(),
    audio(Way::Steps, 0x051e, 0, "Razer Nari Essential").unseen(),
];

fn headset(number: u16) -> Option<&'static Headset> {
    HEADSETS.iter().find(|h| number != 0 && (h.wireless == number || h.cable == number))
}

// Macronix: https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/issues/277
// YS-Tech: https://github.com/HeyOkay/HaloBattery/blob/ee15d11/docs/protocols.md#L3161-L3197
fn barracuda_channel(product: u16, c: &Collection) -> bool {
    let usage = u16::from(product != 0x0552);
    matches!(c.caps, Caps { page: 0xff00, input: 64, output: 64, .. }) && c.caps.usage == usage
}

#[derive(Clone, Copy, Default)]
struct Barracuda {
    level: Option<(Instant, u8)>,
    cable: Option<(Instant, bool)>,
}

impl Barracuda {
    /// Accept complete unsolicited frames only. Replies to remote commands have a different operation.
    /// https://github.com/leag/razer-barracuda/blob/ba3c537/docs/PROTOCOL.md#L130-L192
    /// https://github.com/qu1ncky/BatteryTray/blob/87743c3/src/providers/barracuda.rs#L749-L777
    fn receive(&mut self, product: u16, report: &[u8]) {
        let (size, data) = match report {
            [1, 0x80, size, data @ ..] if product == 0x0552 => (*size, data),
            [2, size, data @ ..] if product != 0x0552 => (*size, data),
            _ => return,
        };
        let Some(mut bytes) = data.get(..usize::from(size)) else { return };
        while let [0x50, 0x49, kind, _, _, _, _, _, lo, hi, rest @ ..] = bytes {
            let len = u16::from_le_bytes([*lo, *hi]);
            let Some((payload, tail)) = rest.split_at_checked(usize::from(len)) else { break };
            if *kind == 8 {
                match payload {
                    [0x20, 2, 1, 0 | 1] => *self = Self::default(),
                    [0x21, 2, 1, level @ 0..=100] => self.level = Some((Instant::now(), *level)),
                    [0x2a, 2, 1, plugged @ 0..=1] => self.cable = Some((Instant::now(), *plugged == 1)),
                    _ => {}
                }
            }
            bytes = tail;
        }
    }
}

/// A change of cable does not refresh the percentage. Neither event enables remote mode.
fn barracuda(device: &HidDevice) -> Reading {
    static EVENTS: Memory<Barracuda> = Memory::new();
    const LIFE: Duration = Duration::from_secs(15 * 60);
    let mut state = EVENTS.get(device).unwrap_or_default();
    let reports = device.overheard(|c| barracuda_channel(device.product, c), ms(100), |_| true);
    for report in reports {
        state.receive(device.product, &report);
    }
    EVENTS.set(device, state);
    let reading = Reading::new(super::id(device), "Razer Barracuda X (2022)", Kind::Headset).unsure();
    match state.level {
        Some((time, level)) if time.elapsed() < LIFE => {
            let charging = state.cable.is_some_and(|(at, plugged)| plugged && at.elapsed() < LIFE);
            reading.level(level).charging(charging)
        }
        _ => reading,
    }
}

/// The last answer of each headset and when it was.
static HEARD: Memory<(Instant, Reading)> = Memory::new();

fn listen(device: &HidDevice, headset: &Headset) -> Reading {
    let before = HEARD.get(device);
    if let Some((when, reading)) = &before {
        let rest = match (headset.way, reading.level) {
            (Way::Shy, Some(_)) => 300,
            (Way::Shy, None) | (_, Some(_)) => 60,
            (_, None) => 0,
        };
        if when.elapsed() < Duration::from_secs(rest) {
            return reading.clone();
        }
    }
    let wired = headset.cable == device.product;
    let mut reading = Reading::new(id_of(RAZER, headset.wireless), headset.name, Kind::Headset).wired(wired);
    if headset.unseen {
        reading = reading.unsure();
    }
    let access = if matches!(headset.way, Way::Short | Way::Buds | Way::Steps) { Access::Features } else { Access::Talk };
    let answer = device.open(access, |c| headset.speaks_on(c)).and_then(|mut port| match headset.way {
        Way::Short => short(&mut *port),
        Way::Buds => buds(&mut *port),
        Way::Steps => steps(&mut *port),
        way => frames(&mut *port, way, if wired { headset.cable_route } else { RELAY }, wired),
    });
    if let Some((level, power)) = answer {
        reading = reading.level(level).power(power);
        if headset.way == Way::Steps {
            reading = reading.trust(Trust::Steps);
            // Whatever the battery has, the charger makes it say 80 %. Keep what it said before.
            if let (Power::Charging, Some(Some(old))) = (power, before.map(|(_, reading)| reading.level)) {
                reading = reading.level(old);
            }
        }
    }
    HEARD.set(device, (Instant::now(), reading.clone()));
    reading
}

/// The headset behind the receiver.
const RELAY: u8 = 0x80;

/// Kraken V4, Barracuda X Chroma, BlackShark V2 HyperSpeed and V3: output report 2 asks and input
/// report 2 answers. The headset also tells things by itself in that report, with a 2 after the
/// command instead of a 1. When it is off, the receiver stays silent or says 255.
fn frames(port: &mut dyn Port, way: Way, route: u8, wired: bool) -> Option<(u8, Power)> {
    const LEVEL: u8 = 0x21;
    const CHARGING: u8 = 0x2a;
    let number = |n| if way == Way::Numbered { n } else { 0 };
    if way == Way::Shy {
        // Version and charger of the receiver, as Synapse does. This wakes up the way to the headset.
        frame(port, 0, 0x02, 0, 50);
        frame(port, 0, CHARGING, 0, 50);
    }
    let mut level = frame(port, route, LEVEL, number(1), 300);
    if level.is_none() || way == Way::Shy && level == Some(0xff) {
        // The link with the headset may be on its way.
        port.pause(ms(if level.is_some() { 400 } else { 20 }));
        level = frame(port, route, LEVEL, number(2), 300);
    }
    let level = level.filter(|l| *l <= 100)?;
    port.pause(ms(20));
    // One that says nothing about its charger while it is on the cable is charging.
    let charging = frame(port, route, CHARGING, number(3), 300).map_or(wired, |v| !matches!(v, 0 | 0xff));
    state(level, charging)
}

fn frame(port: &mut dyn Port, route: u8, command: u8, number: u8, wait: u64) -> Option<u8> {
    let mut question = [0; 64];
    (question[0], question[2], question[6], question[9], question[10]) = (2, 0x60 | number, 4, route, command);
    question[62] = xor(&question[..62]);
    let tag = question[2];
    hid::ask(port, &question, ms(wait), |answer| match answer {
        [2, 2, t, _, _, _, _, _, _, from, c, 1, 1..=48, value, ..]
            if (*t, *c) == (tag, command) && (*from == route || *from == RELAY) =>
        {
            // Some count the number of the report in the sum and some do not.
            let sum = xor(answer.get(1..62)?) ^ answer.get(62)?;
            matches!(sum, 0 | 2).then_some(*value)
        }
        _ => None,
    })
}

/// BlackShark V3 X: the layout of the mice in a feature report of 64 bytes, with the percentage as it is.
fn short(port: &mut dyn Port) -> Option<(u8, Power)> {
    const SHAPE: Shape = Shape { report: 7, length: 64, wait: ms(50), step: ms(50), reads: 6 };
    let level = value(port, &SHAPE, 3, LEVEL).filter(|l| (1..=100).contains(l))?;
    state(level, value(port, &SHAPE, 3, CHARGING) == Some(1))
}

/// Hammerhead V3 X: the same layout again. First which earbuds are connected, then the level of both.
fn buds(port: &mut dyn Port) -> Option<(u8, Power)> {
    const SHAPE: Shape = Shape { report: 2, length: 64, wait: ms(110), step: ms(110), reads: 4 };
    let Answer::Values(link) = ask(port, &SHAPE, 2, [0x18, 0x9a], 1, 1) else { return None };
    let ears = *link.get(1)? & 3;
    if ears == 0 {
        return None;
    }
    let Answer::Values(levels) = ask(port, &SHAPE, 3, LEVEL, 0, 0) else { return None };
    let connected = levels.iter().take(2).zip([1, 2]).filter(|(level, ear)| ears & ear != 0 && **level <= 100);
    state(connected.map(|(level, _)| *level).min()?, false)
}

/// BlackShark V2 Pro of 2020, Barracuda X of 2021 and Nari: feature report 255 asks, and a tenth of
/// a second later it has the answer. With the headset off the old answer stays there, with another start.
fn steps(port: &mut dyn Port) -> Option<(u8, Power)> {
    if !port.set_feature(&[0xff, 0x0a, 0x00, 0xfd, 0x04, 0x12, 0xf1, 0x02, 0x05]) {
        return None;
    }
    for _ in 0..5 {
        port.pause(ms(100));
        if let Some([0xff, 0x0f, 0x05, 0xfe, 0x12, 0x04, 0x1f, 0x08, 0x05, cable, _, power, high, low, level, ..]) =
            port.get_feature(0xff).as_deref()
        {
            // No voltage, no headset.
            return match (high | low, cable, power) {
                (0, ..) => None,
                (_, 6, _) | (_, _, 6) => state(*level, true).map(|(level, _)| (level, Power::Full)),
                _ => state(*level, *cable == 5 || *power == 9),
            };
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::fake::{self, Step, Step::*};
    use std::sync::atomic::{AtomicU32, Ordering};

    const MOUSE: Caps = Caps { page: 0x0001, usage: 0x0002, input: 9, output: 0, feature: 91 };
    const MEDIA: Caps = Caps { page: 0x000c, usage: 0x0001, input: 0, output: 0, feature: 91 };
    const FRAMES: Caps = Caps { page: 0xff14, usage: 0x0001, input: 64, output: 64, feature: 0 };
    const SHORT: Caps = Caps { page: 0xff82, usage: 0x0001, input: 64, output: 64, feature: 64 };
    const STEPS: Caps = Caps { page: 0xff00, usage: 0x0001, input: 64, output: 64, feature: 64 };

    /// Each one is plugged in another place, so that what is learnt from it stays in its test. Only
    /// `ANSWERED` is common: a device that is off here cannot be on in another test through a dock.
    fn device(product: u16, caps: Caps, steps: &[Step]) -> HidDevice {
        static PLACE: AtomicU32 = AtomicU32::new(1);
        HidDevice { place: PLACE.fetch_add(1, Ordering::Relaxed), ..fake::device(RAZER, product, caps, steps) }
    }

    fn left(device: &HidDevice) -> usize {
        device.fake.as_ref().unwrap().left()
    }

    /// Read it and check that the whole script was used.
    fn all(product: u16, caps: Caps, steps: &[Step]) -> Vec<Reading> {
        let device = device(product, caps, steps);
        assert!(supports(&device), "{product:04x}");
        let readings = read(&device);
        assert_eq!(left(&device), 0, "{product:04x} {readings:?}");
        readings
    }

    fn one(product: u16, caps: Caps, steps: &[Step]) -> Reading {
        let mut readings = all(product, caps, steps);
        assert_eq!(readings.len(), 1);
        readings.remove(0)
    }

    fn bytes(text: &str) -> Vec<u8> {
        text.split(' ').map(|byte| u8::from_str_radix(byte, 16).unwrap()).collect()
    }

    /// A report as it was captured, with the sum it had.
    fn captured(text: &str, length: usize, sum: u8) -> Vec<u8> {
        let mut report = bytes(text);
        report.resize(length, 0);
        report[length - 2] = sum;
        report
    }

    /// The report of mice and keyboards without its number, which is zero. The sum is worked out.
    fn packet(text: &str) -> Vec<u8> {
        let mut report = captured(&format!("00 {text}"), 91, 0);
        report[89] = report[3..].iter().fold(0, |sum, byte| sum ^ byte);
        report
    }

    /// A question about the battery to who has this tag, and its answer.
    fn battery(tag: &str, command: &str, values: &str) -> [Step; 2] {
        [
            SetFeature(packet(&format!("00 {tag} 00 00 00 02 07 {command}"))),
            Feature(packet(&format!("02 {tag} 00 00 00 02 07 {command} {values}"))),
        ]
    }

    /// The question of what is paired and an answer with these values, or one that does not know it.
    fn list(values: &str) -> [Step; 2] {
        let answer = if values.is_empty() { "05 1f 00 00 00 31 00 bf" } else { &format!("02 1f 00 00 00 31 00 bf {values}") };
        [SetFeature(packet("00 1f 00 00 00 31 00 bf")), Feature(packet(answer))]
    }

    fn seen(readings: &[Reading]) -> Vec<(&str, Option<u8>)> {
        readings.iter().map(|r| (&*r.id, r.level)).collect()
    }

    /// The Viper V3 Pro of the author at 26 %: the questions about the battery and their answers are
    /// real. It is not known what the first of its two readings said, nor what it says to the list.
    #[test]
    fn reads_a_real_mouse() {
        let steps = [
            SetFeature(captured("00 00 1f 00 00 00 02 07 80", 91, 0x85)),
            Feature(captured("00 01 1f 00 00 00 02 07 80", 91, 0x85)),
            Feature(captured("00 02 1f 00 00 00 02 07 80 00 43", 91, 0xc6)),
            SetFeature(captured("00 00 1f 00 00 00 02 07 84", 91, 0x81)),
            Feature(captured("00 02 1f 00 00 00 02 07 84 00 00", 91, 0x81)),
        ];
        let reading = one(0x00c1, MOUSE, &[&list("")[..], &steps].concat());
        assert_eq!((reading.level, reading.power, reading.trust), (Some(26), Power::OnBattery, Trust::Exact));
        assert_eq!((&*reading.id, &*reading.name, reading.kind), ("1532:00c1", "Razer Viper V3 Pro", Kind::Mouse));
        assert!(reading.certain && !reading.wired);
    }

    /// A Viper V3 Pro SE at 61 %. On its cable it is the same device as through its receiver.
    #[test]
    fn the_cable_and_the_receiver_are_one_mouse() {
        let [question, _] = battery("1f", "80", "00 9c");
        let answer = Feature(captured("00 02 1f 00 00 00 02 07 80 00 9c", 91, 0x19));
        let reading = one(0x00de, MOUSE, &[&[question, answer][..], &battery("1f", "84", "00 01")].concat());
        assert_eq!((&*reading.id, reading.wired), ("1532:00df", true));
        assert_eq!((reading.level, reading.power), (Some(61), Power::Charging));
    }

    /// A Viper V4 Pro, from the notes of VigilWatt. Its answer had the sum of the question.
    #[test]
    fn the_viper_v4_pro_has_another_sum() {
        let [question, _] = battery("1f", "80", "00 ff");
        let answer = Feature(captured("00 02 1f 00 00 00 02 07 80 00 ff", 91, 0x85));
        let reading = one(0x00e6, MEDIA, &[&list("")[..], &[question, answer], &battery("1f", "84", "00 00")].concat());
        assert_eq!((reading.level, reading.power), (Some(100), Power::OnBattery));
    }

    #[test]
    fn a_mouse_that_is_off_stays_without_level() {
        let [question, _] = battery("1f", "80", "00 00");
        let asleep = [vec![question.clone()], vec![Feature(packet("04 1f 00 00 00 02 07 80 00 00")); 8]].concat();
        let busy = vec![Feature(packet("01 1f 00 00 00 02 07 80 00 00")); NORMAL.reads as usize];
        for quiet in [[&asleep[..], &asleep].concat(), [&[question.clone()][..], &busy].concat(), vec![question, Silence]] {
            let reading = one(0x00c1, MOUSE, &[&list("")[..], &quiet].concat());
            assert_eq!((reading.level, reading.certain), (None, true));
        }
    }

    /// It was off the last time, and the receiver still says so for a moment.
    #[test]
    fn a_mouse_that_has_just_woken_up_is_read() {
        let [question, answer] = battery("3f", "80", "00 40");
        let old = Feature(packet("04 3f 00 00 00 02 07 80 00 00"));
        let steps = [&[question, old.clone(), old, answer][..], &battery("3f", "84", "00 00")].concat();
        assert_eq!(one(0x007d, MOUSE, &steps).level, Some(25));
    }

    /// Synapse paints the lights through the same report, and its answers come instead of ours.
    #[test]
    fn answers_for_another_program_do_not_count() {
        let lights = Feature(packet("02 1f 00 00 00 47 0f 03 00 00 00 00 0d ff 00 00"));
        let keyboard = Feature(packet("02 9f 00 00 00 02 07 80 00 ff"));
        let busy = Feature(packet("01 1f 00 00 00 47 0f 03"));
        let damaged = Feature(captured("00 02 1f 00 00 00 02 07 80 00 ff", 91, 0x00));
        let [[ask_list, no_list], [ask, level]] = [list(""), battery("1f", "80", "00 40")];
        let [ask_charging, on_battery] = battery("1f", "84", "00 00");
        let steps = [
            ask_list,
            lights.clone(), // one alone is old
            no_list,
            ask.clone(),
            busy.clone(), // it is no use to insist while it works
            busy.clone(),
            busy,
            lights.clone(),
            lights, // two in a row covered ours: ask again
            ask.clone(),
            keyboard,
            damaged,
            ask,
            level.clone(),
            ask_charging,
            level,
            on_battery,
        ];
        let reading = one(0x00b7, MOUSE, &steps);
        assert_eq!((reading.level, reading.power), (Some(25), Power::OnBattery));
    }

    #[test]
    fn levels_at_the_ends() {
        let read = |level: &str, charging: &str| {
            let steps = [battery("1f", "80", &format!("00 {level}")), battery("1f", "84", &format!("00 {charging}"))].concat();
            let reading = one(0x00a5, MOUSE, &steps);
            (reading.level, reading.power)
        };
        // Zero comes from a receiver that has not heard from the mouse yet.
        assert_eq!(read("00", "00").0, None);
        assert_eq!(read("00", "01"), (Some(0), Power::Charging));
        assert_eq!(read("01", "00"), (Some(1), Power::OnBattery));
        assert_eq!(read("7c", "00"), (Some(49), Power::OnBattery));
        assert_eq!(read("fe", "01"), (Some(100), Power::Full));
        assert_eq!(read("ff", "00"), (Some(100), Power::Full));
    }

    /// A Viper V3 HyperSpeed at 49 %, which works with a common battery: nothing to ask about a charger.
    #[test]
    fn a_mouse_without_charger_gets_fewer_questions() {
        let level = battery("1f", "80", "00 7c");
        let reading = one(0x00b8, MOUSE, &[list("02 01 00 b8 00 ff ff"), level.clone()].concat());
        assert_eq!((reading.level, reading.power), (Some(49), Power::OnBattery));
        // The slow ones have a receiver of the old kind.
        assert_eq!(one(0x0094, MOUSE, &level).level, Some(49));
    }

    #[test]
    fn everybody_is_called_by_its_tag() {
        for (number, caps, tag, has_list) in [
            (0x0025, MOUSE, "ff", false),
            (0x005a, MOUSE, "3f", false),
            (0x0062, MOUSE, "1f", false),
            (0x006f, MOUSE, "1f", true),
            (0x0072, MOUSE, "3f", false),
            (0x007a, MOUSE, "ff", false),
            (0x007b, MOUSE, "ff", false),
            (0x007d, MOUSE, "3f", false),
            (0x0083, MOUSE, "ff", false),
            (0x0088, MOUSE, "1f", true),
            (0x00e2, MEDIA, "1f", false),
            (0x00e6, MEDIA, "1f", true),
            (0x025a, MOUSE, "3f", false),
            (0x025c, MOUSE, "9f", true),
            (0x0258, MEDIA, "1f", false),
            (0x0271, MEDIA, "9f", true),
            (0x0290, MOUSE, "9f", true),
            (0x02cd, MEDIA, "1f", false),
            (0x02d7, MEDIA, "1f", false),
        ] {
            let [question, _] = battery(tag, "80", "00 00");
            let mut steps = if has_list { list("").to_vec() } else { Vec::new() };
            steps.extend([question, Silence]);
            assert_eq!(one(number, caps, &steps).level, None);
        }
    }

    // ---- Receivers with several devices ----

    /// Naga V2 Pro and DeathStalker V2 Pro Tenkeyless on one receiver, from the capture in OpenRazer's issue 1892.
    #[test]
    fn a_receiver_with_a_mouse_and_a_keyboard_gives_two_readings() {
        let [ask_keyboard, keyboard] = battery("9f", "80", "00 c5");
        let batteries = [
            battery("1f", "80", "00 7b").as_slice(),
            &battery("1f", "84", "00 00"),
            &[ask_keyboard, battery("1f", "84", "00 00")[1].clone(), keyboard],
            &battery("9f", "84", "00 00"),
        ]
        .concat();
        // The second time the list gets lost, and both are still there.
        let [list, answer] = list("02 01 00 a8 01 02 96");
        let steps = [&[list.clone(), answer][..], &batteries, &[list, Silence], &batteries].concat();
        let device = device(0x00a8, MOUSE, &steps);
        for _ in 0..2 {
            let readings = read(&device);
            assert_eq!(seen(&readings), [("1532:00a8", Some(48)), ("1532:0296", Some(77))]);
            assert_eq!((&*readings[1].name, readings[1].kind), ("Razer DeathStalker V2 Pro Tenkeyless", Kind::Keyboard));
        }
        assert_eq!(left(&device), 0);
    }

    /// A Viper V3 Pro SE on the receiver of a keyboard that sleeps, from the notes of BatteryHub.
    #[test]
    fn the_mouse_answers_while_the_keyboard_sleeps() {
        let [question, _] = battery("9f", "80", "00 00");
        let asleep = [vec![question], vec![Feature(packet("04 9f 00 00 00 02 07 80 00 00")); 8]].concat();
        let mouse = [list("02 01 00 df 00 02 d5"), battery("1f", "80", "00 5e"), battery("1f", "84", "00 00")];
        let readings = all(0x02d5, MOUSE, &[&mouse.concat()[..], &asleep, &asleep].concat());
        assert_eq!(seen(&readings), [("1532:00df", Some(37)), ("1532:02d5", None)]);
        assert!(readings[1].certain);
    }

    #[test]
    fn lists_that_make_no_sense_are_ignored() {
        let [question, _] = battery("1f", "80", "00 00");
        for values in ["00", "ff", "05 01 00 c5", "02 01 12 34 01 56 78"] {
            let reading = one(0x00c5, MOUSE, &[&list(values)[..], &[question.clone(), Silence]].concat());
            assert_eq!(reading.id, "1532:00c5", "{values}");
        }
        // One that is not in the table is shown once it gives a level.
        let list = slots(&bytes("02 01 00 c5 00 02 ff")).unwrap();
        let stranger = list[1].product.reading(false);
        assert_eq!((list[1].tag, list[1].here, stranger.kind, stranger.certain), (0x9f, false, Kind::Keyboard, false));
        assert!(slots(&[]).is_none() && slots(&[2, 1]).unwrap().is_empty());
    }

    #[test]
    fn a_receiver_that_does_not_know_the_list_is_asked_once() {
        let level = battery("1f", "80", "00 80");
        let charging = battery("1f", "84", "00 00");
        let device = device(0x0088, MOUSE, &[list(""), level.clone(), charging.clone(), level, charging].concat());
        assert_eq!(read(&device), read(&device));
        assert_eq!(left(&device), 0);
    }

    /// The list of a real HyperFlux V2 and the 6 of its mat, which charges the mouse. The keyboard is off.
    #[test]
    fn a_dock_shows_what_is_paired_to_it() {
        let question = SetFeature(packet("00 3f 00 00 00 1f 00 bf"));
        let list = Feature(packet("02 3f 00 00 00 1f 00 bf 02 01 00 cd 00 02 96"));
        let mouse = [[question.clone(), list], battery("1f", "80", "00 a4"), battery("1f", "84", "00 06")];
        let readings = all(0x00cf, MOUSE, &mouse.concat());
        let reading = &readings[0];
        assert_eq!((&*reading.name, reading.level, reading.power), ("Razer Basilisk V3 Pro 35K", Some(64), Power::Charging));
        assert!(readings.get(1).is_none_or(|keyboard| keyboard.level.is_none() && !keyboard.certain));
        let empty = [question, Feature(packet("02 3f 00 00 00 1f 00 bf 02 00 ff ff 00 ff ff"))];
        assert!(all(0x00a4, MOUSE, &empty).is_empty());
        assert!(all(0x00f1, MEDIA, &empty).is_empty());
    }

    #[test]
    fn the_receiver_of_a_docked_mouse_keeps_quiet() {
        let on = [battery("1f", "80", "00 80"), battery("1f", "84", "00 00")].concat();
        let off = [battery("1f", "80", "00 00")[0].clone(), Silence];
        let docked = [SetFeature(packet("00 3f 00 00 00 1f 00 bf")), Feature(packet("02 3f 00 00 00 1f 00 bf 01 01 00 b0"))];
        assert_eq!(seen(&all(0x00a4, MOUSE, &[&docked[..], &on].concat())), [("1532:00b0", Some(50))]);
        assert!(all(0x00b0, MOUSE, &[&list("02 00 00 b0 00 ff ff")[..], &off].concat()).is_empty());
        // Another one of the same model is another mouse.
        assert_eq!(one(0x00c3, MOUSE, &[&list("")[..], &on].concat()).level, Some(50));
        assert_eq!(one(0x00c3, MOUSE, &[&list("")[..], &off].concat()).level, None);
    }

    #[test]
    fn the_turret_has_two_batteries_behind_one_receiver() {
        let mouse = [battery("1f", "80", "00 80"), battery("1f", "84", "00 00")];
        let keyboard = [battery("ff", "80", "01 ff"), battery("ff", "84", "01 00")];
        let readings = all(0x0904, MOUSE, &[mouse, keyboard].concat().concat());
        assert_eq!(seen(&readings), [("1532:0075", Some(50)), ("1532:023e", Some(100))]);
        assert_eq!(readings[1].power, Power::OnBattery);
    }

    // ---- Headsets ----

    /// What Synapse asked a Kraken V4 at 44 % and what it said, from HeadsetControl's pull request 587.
    /// In between, it says by itself that a charger was plugged in at some other time.
    #[test]
    fn reads_a_real_kraken() {
        let steps = [
            Write(captured("02 00 60 00 00 00 04 00 00 80 21", 64, 0xc7)),
            Input(captured("02 02 60 00 00 00 05 00 80 80 21 01 01 2c", 64, 0x6a)),
            Write(captured("02 00 60 00 00 00 04 00 00 80 2a", 64, 0xcc)),
            Input(captured("02 0a 60 56 00 00 05 00 80 80 2a 02 01 01", 64, 0x11)),
            Input(captured("02 02 60 00 00 00 05 00 80 80 2a 01 01 00", 64, 0x4d)),
        ];
        let reading = one(0x056c, FRAMES, &steps);
        assert_eq!((&*reading.id, reading.level, reading.power), ("1532:056c", Some(44), Power::OnBattery));
    }

    /// It answers as if it were behind the receiver, and nothing about the charger: the cable is one.
    #[test]
    fn a_headset_on_its_cable_is_asked_directly() {
        let steps = [
            Write(captured("02 00 61 00 00 00 04 00 00 00 21", 64, 0x46)),
            Input(captured("02 02 60 00 00 00 05 00 80 80 21 01 01 2c", 64, 0x6a)), // to another question
            Input(captured("02 02 61 00 00 00 05 00 80 80 21 01 01 2c", 64, 0x6b)),
            Write(captured("02 00 63 00 00 00 04 00 00 00 2a", 64, 0x4f)),
            Silence,
        ];
        let reading = one(0x056e, FRAMES, &steps);
        assert_eq!((&*reading.id, reading.wired), ("1532:0565", true));
        assert_eq!((reading.level, reading.power), (Some(44), Power::Charging));
    }

    /// A BlackShark V3 Pro at 97 %, from the tests of BatteryTray.
    #[test]
    fn the_blackshark_v3_is_left_in_peace() {
        let wake = [
            Write(captured("02 00 60 00 00 00 04 00 00 00 02", 64, 0x64)),
            Write(captured("02 00 60 00 00 00 04 00 00 00 2a", 64, 0x4c)),
        ];
        let question = Write(captured("02 00 60 00 00 00 04 00 00 80 21", 64, 0xc7));
        let on = [
            question.clone(),
            Input(captured("02 02 60 00 00 00 05 00 00 80 21 01 01 61", 64, 0xa5)),
            Write(captured("02 00 60 00 00 00 04 00 00 80 2a", 64, 0xcc)),
            Input(captured("02 02 60 00 00 00 05 00 00 80 2a 01 01 00", 64, 0xcf)),
        ];
        let device = device(0x0577, FRAMES, &[&wake[..], &on].concat());
        // The second time it is not even opened.
        for _ in 0..2 {
            let reading = &read(&device)[0];
            assert_eq!((reading.level, reading.power), (Some(97), Power::OnBattery));
            assert_eq!(left(&device), 0);
        }
        // 255 is a headset that is off.
        let off = [question, Input(captured("02 02 60 00 00 00 05 00 00 80 21 01 01 ff", 64, 0x3b))];
        assert_eq!(one(0x057a, FRAMES, &[&wake[..], &off, &off].concat()).level, None);
    }

    #[test]
    fn a_silent_headset_is_off() {
        let question = Write(bytes("02 00 60 00 00 00 04 00 00 80 21"));
        let damaged = Input(captured("02 02 60 00 00 00 05 00 80 80 21 01 01 2c", 64, 0x6b));
        assert_eq!(one(0x0574, FRAMES, &[question.clone(), Silence, question, damaged]).level, None);
    }

    /// The bytes of OpenRazer's pull request 2899 with the level of HaloBattery's issue 280.
    #[test]
    fn new_keyboards_use_their_own_tag_without_listing_slots() {
        for (radio, cable) in [(0x02b4, 0x02b3), (0x02f5, 0x02f4)] {
            for (pid, tag) in [(radio, "9f"), (cable, "1f")] {
                let steps = [battery(tag, "80", "00 80"), battery(tag, "84", "00 00")].concat();
                let reading = one(pid, MEDIA, &steps);
                assert_eq!((reading.kind, reading.level, reading.wired), (Kind::Keyboard, Some(50), pid == cable));
                assert_eq!(&*reading.id, format!("1532:{radio:04x}"));
                assert!(!reading.certain);
            }
        }
    }

    #[test]
    fn reads_the_blackshark_v3_x() {
        let question = captured("07 00 03 00 00 00 02 07 80", 64, 0x85);
        let steps = [
            SetFeature(question.clone()),
            Feature(question.clone()), // it comes back until there is an answer
            Feature(captured("07 02 03 00 00 00 02 07 80 00 31", 64, 0xb4)),
            SetFeature(captured("07 00 03 00 00 00 02 07 84", 64, 0x81)),
            Feature(captured("07 02 03 00 00 00 02 07 84 00 01", 64, 0x80)),
        ];
        let reading = one(0x057d, SHORT, &steps);
        assert_eq!((reading.level, reading.power), (Some(49), Power::Charging));
        let barracuda = one(0x05b2, SHORT, &steps);
        assert_eq!((barracuda.level, barracuda.power, barracuda.certain), (Some(49), Power::Charging, false));
        assert!(!supports(&device(0x05b3, SHORT, &[])));
        let off = Feature(captured("07 02 03 00 00 00 02 07 80 ff ff", 64, 0x85));
        assert_eq!(one(0x057c, SHORT, &[SetFeature(question), off]).level, None);
    }

    /// The two answers that Synapse wrote in its log, from HaloBattery's pull request 579.
    #[test]
    fn reads_real_earbuds() {
        let read = |ears: u8, levels: &str, sum: u8| {
            let steps = [
                SetFeature(captured("02 00 02 00 00 00 01 18 9a 01", 64, 0x82)),
                Feature(captured(&format!("02 02 02 00 00 00 03 18 9a 01 {ears:02x} 00"), 64, 0x80 ^ ears)),
                SetFeature(captured("02 00 03 00 00 00 00 07 80", 64, 0x87)),
                Feature(captured(&format!("02 02 03 00 00 00 02 07 80 {levels}"), 64, sum)),
            ];
            let script = &steps[..if ears == 0 { 2 } else { 4 }];
            let original = one(0x0a64, SHORT, script);
            for pid in [0x0a61, 0x0a68, 0x0a6c, 0x0a81] {
                let reading = one(pid, SHORT, script);
                assert_eq!((reading.level, reading.certain), (original.level, false));
            }
            original.level
        };
        assert_eq!(read(3, "5e 5e", 0x85), Some(94));
        assert_eq!(read(3, "5e 10", 0xcb), Some(16));
        assert_eq!(read(1, "5e 10", 0xcb), Some(94));
        assert_eq!(read(3, "ff ff", 0x85), None);
        assert_eq!(read(0, "5e 5e", 0x85), None);
    }

    fn step_answer(end: &str) -> Step {
        Feature(bytes(&format!("ff 0f 05 fe 12 04 1f 08 05 {end}")))
    }

    /// Answers of a BlackShark V2 Pro of 2020, from HaloBattery, and of a Nari.
    #[test]
    fn reads_the_headsets_with_steps() {
        let question = SetFeature(bytes("ff 0a 00 fd 04 12 f1 02 05"));
        let old = Feature(bytes("ff 01 00 fe 12 04 1f 08 05 05 03 09 10 88 50"));
        let read = |number, end: &str| {
            let reading = one(number, STEPS, &[question.clone(), old.clone(), step_answer(end)]);
            (reading.level, reading.power, reading.trust)
        };
        assert_eq!(read(0x0528, "03 05 01 0e c0 50"), (Some(80), Power::OnBattery, Trust::Steps));
        assert_eq!(read(0x0528, "03 05 03 0d a0 0a"), (Some(10), Power::OnBattery, Trust::Steps));
        assert_eq!(read(0x0528, "06 05 06 10 88 64"), (Some(100), Power::Full, Trust::Steps));
        assert_eq!(read(0x051c, "03 05 02 0d e0 1e"), (Some(30), Power::OnBattery, Trust::Steps));
        assert_eq!(read(0x0536, "03 05 01 00 00 50").0, None); // no voltage
        assert_eq!(one(0x0528, STEPS, &[&[question.clone()][..], &vec![old.clone(); 5]].concat()).level, None);
    }

    #[test]
    fn the_charger_does_not_make_up_a_level() {
        let question = SetFeature(bytes("ff 0a 00 fd 04 12 f1 02 05"));
        let device = device(0x0528, STEPS, &[question, step_answer("05 03 09 10 80 50")]);
        let before = Reading::new("1532:0528".into(), "Razer BlackShark V2 Pro (2020)", Kind::Headset).level(10);
        HEARD.set(&device, (Instant::now() - Duration::from_secs(90), before));
        let reading = &read(&device)[0];
        assert_eq!((reading.level, reading.power), (Some(10), Power::Charging));
    }

    // ---- What is supported ----

    #[test]
    fn no_number_is_twice_in_the_tables() {
        let products = PRODUCTS.iter().flat_map(|p| [p.wireless, p.cable]);
        let headsets = HEADSETS.iter().flat_map(|h| [h.wireless, h.cable]);
        let mut numbers: Vec<u16> = products.chain(headsets).chain(HUBS.iter().copied()).filter(|n| *n != 0).collect();
        numbers.sort();
        assert!(numbers.windows(2).all(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn barracuda_notifications_never_need_remote_mode() {
        for pid in [0x0552, 0x0550, 0x054e] {
            let caps = Caps { usage: u16::from(pid != 0x0552), feature: 0, ..STEPS };
            let place = device(pid, caps, &[]).place;
            let event = |data: &str| {
                let mut report = if pid == 0x0552 { vec![1, 0x80] } else { vec![2] };
                report.extend(fake::hex(data));
                Input(report)
            };
            let check = |steps: &[Step]| {
                let d = HidDevice { place, ..device(pid, caps, steps) };
                assert!(supports(&d));
                let r = read(&d).remove(0);
                assert!(!r.certain);
                assert_eq!(left(&d), 0);
                (r.level, r.power)
            };
            let link = event("0e 50 49 08 f8 4c 70 69 00 04 00 20 02 01 01");
            let both = event("1c 50 49 08 01 00 00 00 00 04 00 21 02 01 36 50 49 08 02 00 00 00 00 04 00 2a 02 01 01");
            assert_eq!(check(&[link.clone(), both.clone()]), (Some(54), Power::Charging));
            assert_eq!(check(&[Silence]), (Some(54), Power::Charging));
            let unplug = event("0e 50 49 08 03 00 00 00 00 04 00 2a 02 01 00");
            assert_eq!(check(&[unplug]), (Some(54), Power::OnBattery));
            let lost = event("0e 50 49 08 f7 0d 32 69 00 04 00 20 02 01 00");
            assert_eq!(check(&[lost]).0, None);
            assert_eq!(check(&[both, link]).0, None);
            for bad in [
                "0d 50 49 08 00 00 00 00 00 04 00 21 02 01 3c",
                "0e 50 49 08 00 00 00 00 00 04 00 21 01 01 3c",
                "0e 50 49 08 00 00 00 00 00 04 00 21 02 01 ff",
            ] {
                assert_eq!(check(&[event(bad)]).0, None);
            }
            assert!(!supports(&device(pid, Caps { usage: caps.usage ^ 1, ..caps }, &[])));
        }
    }

    #[test]
    fn products_without_battery_are_left_alone() {
        // Huntsman Mini, Ornata V2, Huntsman Elite, Basilisk V3, Basilisk V3 35K, DeathAdder V3, Viper 8KHz, an old
        // dock with lights and a few more.
        let wired =
            [0x0257, 0x025d, 0x0226, 0x0099, 0x00cb, 0x00b2, 0x0091, 0x007e, 0x0068, 0x024e, 0x02a1, 0x02a5, 0x028d, 0x0c00];
        for number in wired {
            assert!(!supports(&device(number, MOUSE, &[])) && !supports(&device(number, MEDIA, &[])), "{number:04x}");
        }
        // Headsets that would need another mode in the receiver, or that use a serial port.
        for number in [0x0555, 0x0a49, 0x053a, 0x053c, 0x052c] {
            assert!([FRAMES, SHORT, STEPS].iter().all(|caps| !supports(&device(number, *caps, &[]))), "{number:04x}");
        }
        assert!(!supports(&device(0, MOUSE, &[])));
    }

    #[test]
    fn only_the_right_collection_of_a_usb_device() {
        let mouse = || device(0x00c1, MOUSE, &[]);
        assert!(supports(&mouse()));
        assert!(!supports(&device(0x00c1, Caps { feature: 0, ..MOUSE }, &[])));
        assert!(!supports(&device(0x00c1, Caps { usage: 0x0006, ..MOUSE }, &[])));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..mouse() }));
        assert!(!supports(&HidDevice { bus: Bus::Virtual, ..mouse() }));
        assert!(!supports(&HidDevice { vendor: 0x046d, ..mouse() }));
        assert!(!supports(&device(0x057a, Caps { page: 0xff13, input: 62, output: 62, ..FRAMES }, &[])));
        assert!(!supports(&device(0x0528, FRAMES, &[])));
        // Only the hub of the Kraken V4 Pro talks on this page.
        assert!(supports(&device(0x0568, STEPS, &[])) && !supports(&device(0x056c, STEPS, &[])));
    }
}
