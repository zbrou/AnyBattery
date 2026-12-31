//! ASUS: ROG, TUF, TX and ProArt mice, keyboards and headsets.
//!
//! Almost all of them take the same kind of question: 12 and a number. The answer starts with the
//! same bytes. FF AA instead means that the device is asleep, off, out of reach or does not know it.
//!
//! - Mice: 12 07 on the collection FF01:0001. Older ones only count quarters.
//! - Keyboards: 12 01 on FF00:0001.
//! - Headsets: 12 07 for the level and 12 08 for the charger, on FF00:0001 with the report ID CC.
//! - The ROG Omni and SpeedNova receivers take one mouse and one keyboard, and have a collection for
//!   each. One more collection answers 01 A0 00 with the product numbers of what is paired. Newer
//!   models have a receiver made in the same way.
//! - The ROG Strix Go 2.4 and the TUF Gaming H3 only give a voltage, in a feature report.
//!
//! Reports that start with 50 or 51 after the ID change settings: none of them is here.
//!
//! Sources:
//! - Models, offsets and pair lists: <https://github.com/seerge/g-helper> (app/Peripherals) and the
//!   conversations that its users attach to the issues.
//! - Report lengths and checks against ASUS's program: <https://github.com/HeyOkay/HaloBattery> and
//!   <https://github.com/ferloom/Wireless-Device-Battery-Monitor>, also for the steps of the Strix Go.
//! - ROG Delta S Wireless: <https://github.com/mstfemre/riasdelta>.
//! - Numbers of the newest models: ASUS's own web page, as noted down in
//!   <https://github.com/battery-hub/battery-hub> and <https://github.com/youmikk/X-Battery>.

use super::{Driver, id_of, name_or};
use crate::hid::{self, Access, Bus, Caps, Collection, HidDevice, Port};
use crate::model::{Kind, Power, Reading, Trust};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "asus", supports, read };

const ASUS: u16 = 0x0b05;
const OMNI: u16 = 0x1ace;
const SPEEDNOVA: u16 = 0x1ad0;

/// Models that are asked in the same way.
struct Family {
    kind: Kind,
    /// The collection that takes the question, and the report ID it has there.
    channel: fn(&Collection) -> bool,
    report: u8,
    access: Access,
    /// Asks and adds to the reading what the device says. Nothing when it does not answer.
    ask: Ask,
    /// False when nobody has confirmed it yet. Those are shown once they have answered.
    confirmed: bool,
    models: &'static [Model],
}

type Ask = fn(&mut dyn Port, u8, Reading) -> Option<Reading>;

/// Number of the wireless link, number on the cable (zero when there is no other) and name.
/// The first one is what its own receiver has on USB or what a shared receiver has in its list.
type Model = (u16, u16, &'static str);

const MOUSE: Family = Family {
    kind: Kind::Mouse,
    channel: |c| c.caps == both_ways(0xff01, 65),
    report: 0,
    access: Access::Talk,
    ask: mouse,
    confirmed: true,
    models: &[],
};
const KEYBOARD: Family = Family { kind: Kind::Keyboard, channel: |c| c.caps == both_ways(0xff00, 65), ask: keyboard, ..MOUSE };
const HEADSET: Family =
    Family { kind: Kind::Headset, channel: |c| c.caps == both_ways(0xff00, 64), report: 0xcc, ask: headset, ..MOUSE };

const STRIX_GO: Family = Family {
    channel: |c| (c.caps.page, c.caps.usage, c.caps.feature) == (0xff00, 1, 64),
    access: Access::Features,
    ask: strix_go,
    ..HEADSET
};

const FAMILIES: &[Family] = &[
    Family {
        models: &[
            (0x1a1a, 0x1a18, "ROG Chakram X"),
            (0x197f, 0x197d, "ROG Gladius III Wireless"),
            (0x1a72, 0x1a70, "ROG Gladius III Wireless AimPoint"),
            (0x1b0c, 0x1b0a, "ROG Gladius III Wireless AimPoint EVA-02 Edition"),
            (0x1a94, 0x1a92, "ROG Harpe Ace Aim Lab Edition"),
            (0x1b69, 0x1b67, "ROG Harpe Ace Extreme"),
            (0x1b65, 0x1b63, "ROG Harpe Ace Mini"),
            (0x1c6b, 0x1c69, "ROG Harpe II Ace"),
            (0x1d7c, 0x1d7a, "ROG Harpe II Extreme Edition 20"),
            (0x1a68, 0x1a66, "ROG Keris Wireless AimPoint"),
            (0x1b18, 0x1b16, "ROG Keris II Ace"),
            (0x1c0e, 0x1c0c, "ROG Keris II Origin"),
            (0x1d4e, 0x1d4c, "ROG Keris II Origin-KJP"),
            (0x1979, 0x1977, "ROG Spatha X"),
            (0x1ad7, 0, "ROG Strix Impact III Wireless"),
            (0x19f4, 0, "TUF Gaming M4 Wireless"),
            (0x1c57, 0x1c56, "TUF Gaming Mini Miku Edition"),
            (0x1a8d, 0, "TX Gaming Mouse"),
            (0x1af5, 0x1af3, "TX Gaming Mouse Mini"),
            (0x1c5a, 0, "TX Gaming Mouse Mini Miku Edition"),
            (0x1a24, 0, "SmartO Mouse MD200"),
        ],
        ..MOUSE
    },
    Family {
        ask: quarters,
        models: &[
            (0x18e5, 0x18e3, "ROG Chakram"),
            (0x18a0, 0, "ROG Gladius II Wireless"),
            (0x1960, 0x195e, "ROG Keris Wireless"),
            (0x1a59, 0x1a57, "ROG Keris Wireless EVA Edition"),
            (0x1908, 0x1906, "ROG Pugio II"),
            (0x1949, 0x1947, "ROG Strix Impact II Wireless"),
        ],
        ..MOUSE
    },
    // The usage page of these two is not known. Their interface is, and that it takes 64 bytes each way.
    Family { channel: |c| on_interface(c, 1), ask: strix_carry, models: &[(0x18b4, 0, "ROG Strix Carry")], ..MOUSE },
    Family { channel: |c| on_interface(c, 3), models: &[(0x1cd3, 0x1cd5, "ProArt Mouse MD301")], ..MOUSE },
    Family {
        confirmed: false,
        models: &[
            (0x1dc2, 0x1dc0, "ROG Chakram II"),
            (0x1dbf, 0x1db0, "ROG Gladius IV Ace"),
            (0x1e4f, 0x1e4e, "ROG Gladius IV Ace Max"),
            (0x1e32, 0x1e2f, "ROG Harpe II Ace Mini"),
            (0x1e52, 0x1e51, "ROG Harpe II Ace Mini Demon1 Edition"),
            (0x1e4b, 0x1e4a, "ROG Harpe II Ace-PBZ"),
            (0x1de0, 0x1dde, "ROG Spatha X 65K"),
        ],
        ..MOUSE
    },
    Family {
        models: &[
            (0x1a85, 0x1a83, "ROG Azoth"),
            (0x1c12, 0x1c10, "ROG Azoth 96 HE"),
            (0x1b42, 0x1b3f, "ROG Azoth Extreme"),
            (0x1cf1, 0x1cef, "ROG Azoth Extreme SE"),
            (0x1c25, 0x1c24, "ROG Azoth X"),
            (0x196b, 0, "ROG Claymore II"),
            (0x1cea, 0x1ce8, "ROG Strix Morph 96 Wireless"),
            (0x1e5d, 0x1e5b, "ROG Strix Morph 96 Wireless-PBZ"),
            (0x1a07, 0, "ROG Strix Scope RX TKL Wireless Deluxe"),
            (0x1ab0, 0x1aae, "ROG Strix Scope II 96 Wireless"),
            (0x1b7a, 0x1b78, "ROG Strix Scope II 96 RX Wireless"),
            (0x1d6a, 0, "TX75 Analog"),
        ],
        ..KEYBOARD
    },
    Family {
        ask: falchion,
        models: &[(0x193e, 0x193c, "ROG Falchion"), (0x1b06, 0x1b04, "ROG Falchion RX Low Profile")],
        ..KEYBOARD
    },
    Family {
        confirmed: false,
        models: &[
            (0x1da0, 0x1d9e, "ROG Azoth II"),
            (0x1da4, 0x1da2, "ROG Azoth Extreme Edition 20"),
            (0x1c31, 0x1c2f, "ROG Falcata"),
            (0x1e0c, 0x1e0a, "ROG Strix Morph 96 X Wireless"),
            (0x19f8, 0, "ROG Strix Scope NX Wireless Deluxe"),
            (0x1d47, 0x1d45, "ProArt Keyboard KD300"),
        ],
        ..KEYBOARD
    },
    Family { models: &[(0x1b84, 0x1b82, "ROG Pelta"), (0x1afa, 0, "ROG Delta II"), (0x1d41, 0, "ROG Delta II-KJP")], ..HEADSET },
    // Gear Link: https://github.com/battery-hub/battery-hub/blob/3dbfdd4/src/main/hid/drivers/table.js#L2654-L2726
    // https://github.com/battery-hub/battery-hub/blob/3dbfdd4/src/main/hid/cable.js#L78-L79
    Family { confirmed: false, models: &[(0x1e6b, 0, "ROG Delta II-PBZ"), (0x1e1b, 0x1e1d, "ROG Pelta v2")], ..HEADSET },
    Family { confirmed: false, ask: delta_x, models: &[(0x1de5, 0, "ROG Delta II X")], ..HEADSET },
    Family { confirmed: false, ask: cetra_open, models: &[(0x1d18, 0, "ROG Cetra True Wireless II OLED")], ..HEADSET },
    Family { ask: cetra_speednova, models: &[(0x1ad3, 0, "ROG Cetra True Wireless SpeedNova")], ..HEADSET },
    Family { ask: cetra_open, models: &[(0x1cac, 0, "ROG Cetra Open Wireless")], ..HEADSET },
    Family {
        channel: |c| c.caps == both_ways(0xff00, 65),
        report: 0,
        ask: delta_s,
        models: &[(0x1a31, 0, "ROG Delta S Wireless")],
        ..HEADSET
    },
    Family { models: &[(0x18d6, 0x18d7, "ROG Strix Go 2.4")], ..STRIX_GO },
    // https://github.com/ferloom/Wireless-Device-Battery-Monitor/pull/1030
    Family { confirmed: false, models: &[(0x194f, 0, "ROG Strix Go 2.4 Electro Punk")], ..STRIX_GO },
    Family {
        channel: |c| c.caps == Caps { feature: 64, ..both_ways(0xff00, 64) },
        access: Access::Features,
        ask: tuf_h3,
        models: &[(0x1963, 0, "TUF Gaming H3 Wireless")],
        ..HEADSET
    },
];

/// Other numbers that a receiver can have in its list for the same mouse.
const SAME: &[(u16, u16)] = &[(0x1a6a, 0x1a68), (0x1b1a, 0x1b18), (0x1b68, 0x1b69)];

/// A collection of ASUS's own, with reports of the same length in both directions.
const fn both_ways(page: u16, length: u16) -> Caps {
    Caps { page, usage: 1, input: length, output: length, feature: 0 }
}

fn on_interface(c: &Collection, number: u8) -> bool {
    c.interface == Some(number) && c.caps.page >= 0xff00 && (c.caps.input, c.caps.output) == (65, 65)
}

fn find(number: u16) -> Option<(&'static Family, &'static Model)> {
    let number = SAME.iter().find(|(other, _)| *other == number).map_or(number, |(_, usual)| *usual);
    FAMILIES.iter().find_map(|family| {
        let model = family.models.iter().find(|m| number != 0 && (m.0 == number || m.1 == number))?;
        Some((family, model))
    })
}

/// Receivers for several devices use report 1 for themselves, 2 for the keyboard and 3 for the mouse.
fn is_shared(device: &HidDevice) -> bool {
    [0xff02, 0xff00, 0xff01].into_iter().all(|page| device.has(|c| is_shared_channel(c, page)))
}

/// The one with this page. The keyboard part of the TX75 Analog takes one byte more than it needs.
fn is_shared_channel(c: &Collection, page: u16) -> bool {
    [64, 65].into_iter().any(|output| c.caps == Caps { output, ..both_ways(page, 64) })
}

fn supports(device: &HidDevice) -> bool {
    device.vendor == ASUS
        && device.bus == Bus::Usb
        && (is_shared(device) || find(device.product).is_some_and(|(family, _)| device.has(family.channel)))
}

fn read(device: &HidDevice) -> Vec<Reading> {
    if is_shared(device) {
        return read_shared(device);
    }
    let Some((family, model)) = find(device.product) else { return Vec::new() };
    let port = device.open(family.access, family.channel);
    vec![complete(port, family.ask, family.report, blank(device, family, model))]
}

fn blank(device: &HidDevice, family: &Family, model: &Model) -> Reading {
    let reading = Reading::new(id_of(ASUS, model.0), format!("ASUS {}", model.2), family.kind);
    Reading { certain: family.confirmed && device.product != 0x18d7, wired: device.product == model.1, ..reading }
}

/// The reading with what the device says, or as it was if it says nothing.
fn complete(port: Option<Box<dyn Port>>, ask: Ask, report: u8, reading: Reading) -> Reading {
    let answered = port.and_then(|mut port| ask(&mut *port, report, reading.clone()));
    let mut reading = answered.unwrap_or(reading);
    if reading.wired && reading.level == Some(100) && reading.power == Power::OnBattery {
        reading.power = Power::Full; // on the cable they stop charging at 100 %
    }
    reading
}

/// The mouse and the keyboard of a shared receiver, each in its own collection.
fn read_shared(device: &HidDevice) -> Vec<Reading> {
    let mut paired = paired(device);
    if paired.is_empty() && device.product != OMNI {
        paired.push((device.product, 3)); // the others come with one device, nearly always a mouse
    }
    let mut readings: Vec<Reading> = Vec::new();
    for (number, report) in paired {
        // A second Azoth 96 HE pairing ID, not a standalone USB product.
        // https://github.com/wushuai0802/myfinder-device-battery/issues/4033
        let azoth = device.product == SPEEDNOVA && (number, report) == (0x1ec3, 2);
        let listed = find(if azoth { 0x1c12 } else { number }).filter(|(family, _)| family.kind != Kind::Headset);
        let kind = listed.map_or(if report == 2 { Kind::Keyboard } else { Kind::Mouse }, |(family, _)| family.kind);
        if readings.iter().any(|r| r.kind == kind) {
            continue; // there is only one collection for each kind
        }
        let (page, report, usual) = if kind == Kind::Keyboard { (0xff00, 2, &KEYBOARD) } else { (0xff01, 3, &MOUSE) };
        let model = if kind == Kind::Mouse { listed.or_else(|| speednova_mouse(device)) } else { listed };
        let (family, reading) = match model {
            Some((family, model)) => (family, blank(device, family, model)),
            None => (usual, Reading::new(id_of(ASUS, number), unknown(device, kind), kind)),
        };
        let certain = !azoth && listed.is_some_and(|(family, _)| family.confirmed);
        let port = device.open(Access::Talk, |c| is_shared_channel(c, page));
        readings.push(complete(port, family.ask, report, Reading { certain, ..reading }));
    }
    readings
}

/// Product number and report ID of what is paired to a shared receiver, also when it is off.
fn paired(device: &HidDevice) -> Vec<(u16, u8)> {
    if !matches!(device.product, OMNI | SPEEDNOVA) {
        return Vec::new(); // nobody has tried this question on the newer ones
    }
    let Some(mut port) = device.open(Access::Talk, |c| is_shared_channel(c, 0xff02)) else { return Vec::new() };
    let mut list = || {
        let answer = |r: &[u8]| r.strip_prefix(&[1, 0xa0, 0]).map(<[u8]>::to_vec);
        hid::ask(&mut *port, &[1, 0xa0, 0, 0], Duration::from_millis(250), answer)
    };
    // How many there are comes first, in two bytes. Then four bytes each, and zeros up to the end.
    let list = list().or_else(list).unwrap_or_default();
    let (slots, _) = list.get(2..).unwrap_or_default().as_chunks();
    slots.iter().map(|&[low, high, report, _]| (u16::from_le_bytes([low, high]), report)).take_while(|slot| slot.0 != 0).collect()
}

/// The mouse that comes with the SpeedNova receiver, in case its number in the list is not the expected one.
fn speednova_mouse(device: &HidDevice) -> Option<(&'static Family, &'static Model)> {
    let number = if device.label.to_uppercase().contains("EXTREME") { 0x1d7c } else { 0x1c6b };
    find(number).filter(|_| device.product == SPEEDNOVA)
}

/// Name for something that is in no table. A receiver made for one mouse is called like the mouse.
fn unknown(device: &HidDevice, kind: Kind) -> String {
    let label = device.label.to_uppercase();
    match kind {
        Kind::Keyboard => "ASUS ROG keyboard".into(),
        _ if label.is_empty() || label.contains("RECEIVER") => "ASUS ROG mouse".into(),
        _ => name_or(device, "ASUS"),
    }
}

/// Ask 12 `what` and return the start of the answer, or nothing when the device is off or asleep.
fn question(port: &mut dyn Port, report: u8, what: u8) -> Option<[u8; 14]> {
    // The inner option is empty when it refuses.
    let heard = |r: &[u8]| match r {
        [id, 0xff, 0xaa, ..] if *id == report => Some(None),
        [id, 0x12, w, _, _, 0xff, 0xaa, ..] if (*id, *w) == (report, what) => Some(None),
        [id, 0x12, w, ..] if (*id, *w) == (report, what) => r.first_chunk().copied().map(Some),
        _ => None,
    };
    // After a while without use they often refuse the first question and answer the next one. The second
    // one also gives more time to a slow answer to the first.
    let start = Instant::now();
    for _ in 0..2 {
        let remaining = || Duration::from_millis(460).saturating_sub(start.elapsed());
        let timeout = remaining().min(Duration::from_millis(250));
        let mut answer = hid::ask_within(port, &[report, 0x12, what], timeout, heard);
        if answer == Some(None) {
            // It may have refused what another program asked, so ours can still come.
            answer = hid::wait_for(port, remaining().min(Duration::from_millis(150)), &mut |r| heard(r).filter(Option::is_some));
        }
        if let Some(Some(start)) = answer {
            return Some(start);
        }
    }
    None
}

/// They say 0 when they are asleep, and headsets FE until they know it.
fn percent(level: u8) -> Option<u8> {
    (1..=100).contains(&level).then_some(level)
}

fn mouse(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    let r = question(port, report, 0x07)?;
    Some(reading.level(percent(r[5])?).charging(r[10] != 0))
}

fn quarters(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    let r = question(port, report, 0x07)?;
    Some(reading.level(percent(r[5].checked_mul(25)?)?).charging(r[10] != 0).trust(Trust::Steps))
}

/// It runs on AA cells, and where others have the level it has the time until it sleeps.
fn strix_carry(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    let r = question(port, report, 0x07)?;
    Some(reading.level(percent(r[7].checked_mul(25)?)?).trust(Trust::Steps))
}

fn keyboard(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    let r = question(port, report, 0x01)?;
    Some(reading.level(percent(r[6])?).charging(r[9] == 1))
}

/// The first Falchion has a scale of ten where the others have the percentage, which comes later.
fn falchion(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    let r = question(port, report, 0x01)?;
    let trust = if r[6] == r[11] { Trust::Exact } else { Trust::Steps };
    Some(reading.level(percent(r[11])?).charging(r[9] == 1).trust(trust))
}

fn headset(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    let level = percent(question(port, report, 0x07)?[6])?;
    Some(reading.level(level).charging(question(port, report, 0x08).is_some_and(|r| r[5] == 1)))
}

fn cetra_speednova(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    let r = question(port, report, 0x07)?;
    earbuds(port, report, reading, [r[6], r[7]], 0x08)
}

/// Same as the others with other numbers: 07 is something else here.
fn delta_x(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    let level = percent(question(port, report, 0x12)?[5])?;
    Some(reading.level(level).charging(question(port, report, 0x11).is_some_and(|r| r[5] == 1)))
}

fn cetra_open(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    let r = question(port, report, 0x12)?;
    earbuds(port, report, reading, [r[5], r[6]], 0x11)
}

/// The earbud with less left, without the one that says nothing. The charger is 1 for the left one, 2 for
/// the right one, 3 for both and FF when it is not known.
fn earbuds(port: &mut dyn Port, report: u8, reading: Reading, levels: [u8; 2], charger: u8) -> Option<Reading> {
    let level = levels.into_iter().filter_map(percent).min()?;
    Some(reading.level(level).charging(question(port, report, charger).is_some_and(|r| (1..=3).contains(&r[5]))))
}

/// It never tells that it is charging.
fn delta_s(port: &mut dyn Port, report: u8, reading: Reading) -> Option<Reading> {
    Some(reading.level(percent(question(port, report, 0x07)?[6])?))
}

/// The steps are the ones of ASUS's program, higher while charging because the charger adds voltage.
fn strix_go(port: &mut dyn Port, _: u8, reading: Reading) -> Option<Reading> {
    let request = [0xff, 0x08, 0, 0xfd, 0x04, 0x12, 0xf1, 0x03, 0x52, 0x01];
    voltage(port, reading, request, 0x1b, 0x0a, [[3_670, 3_760, 3_930], [3_970, 4_060, 4_110]])
}

/// Its steps are the usual curve of such a battery, rounded up as ASUS's program does.
fn tuf_h3(port: &mut dyn Port, _: u8, reading: Reading) -> Option<Reading> {
    let request = [0xff, 0x07, 0, 0xfd, 0x04, 0x0c, 0xf1, 0x02, 0x01, 0];
    voltage(port, reading, request, 0x12, 0x05, [[3_735, 3_813, 3_958]; 2])
}

/// Ask for the voltage. `tops` are the highest millivolts of 25, 50 and 75 %, on battery and charging.
fn voltage(
    port: &mut dyn Port,
    reading: Reading,
    request: [u8; 10],
    length: u8,
    charger: u8,
    tops: [[u16; 3]; 2],
) -> Option<Reading> {
    for _ in 0..3 {
        port.set_feature(&request);
        port.pause(Duration::from_millis(45));
        let report = port.get_feature(request[0]).unwrap_or_default();
        // When the headset is off, or another program asks at the same time, it is an old copy with another length.
        let fresh = |r: &&[u8; 14]| (r[0], r[1], r[3], r[4], r[8]) == (request[0], length, 0xfe, request[5], 1);
        let Some(r) = report.first_chunk().filter(fresh) else { continue };
        let millivolts = u16::from_le_bytes([r[11], r[12]]);
        if !(3_000..=4_500).contains(&millivolts) {
            return None;
        }
        let charging = r[9] == charger;
        let below = tops[usize::from(charging)].into_iter().filter(|top| millivolts <= *top).count() as u8;
        return Some(reading.level(100 - 25 * below).charging(charging).trust(Trust::Steps));
    }
    None
}

#[cfg(test)]
mod tests {
    //! The answers come from the logs and notes of owners in the issues of the projects above, except
    //! where it says that they are made up.

    use super::*;
    use crate::hid::{fake, fake::Step};
    use std::collections::HashSet;

    const MICE: Caps = both_ways(0xff01, 65);
    const KEYBOARDS: Caps = both_ways(0xff00, 65);
    const HEADSETS: Caps = both_ways(0xff00, 64);
    const SHARED: [Caps; 3] = [both_ways(0xff02, 64), both_ways(0xff00, 64), both_ways(0xff01, 64)];

    fn hex(text: &str) -> Vec<u8> {
        text.split_whitespace().map(|byte| u8::from_str_radix(byte, 16).unwrap()).collect()
    }

    /// Lines with ">" are what the driver has to send, the others what comes back, and an empty one is silence.
    fn script(lines: &[&str]) -> Vec<Step> {
        let step = |line: &&str| match line.strip_prefix('>') {
            Some(question) => Step::Write(hex(question)),
            None if line.is_empty() => Step::Silence,
            None => Step::Input(hex(line)),
        };
        lines.iter().map(step).collect()
    }

    /// Same, for the two headsets that use feature reports.
    fn features(lines: &[&str]) -> Vec<Step> {
        let step = |line: &&str| match line.strip_prefix('>') {
            Some(question) => Step::SetFeature(hex(question)),
            None => Step::Feature(hex(line)),
        };
        lines.iter().map(step).collect()
    }

    fn all(device: &HidDevice) -> Vec<Reading> {
        assert!(supports(device), "{:04x} is not supported", device.product);
        let readings = read(device);
        assert_eq!(device.fake.as_ref().unwrap().left(), 0, "{:04x} did not follow the script", device.product);
        readings
    }

    fn one(device: &HidDevice) -> Reading {
        let readings = all(device);
        assert_eq!(readings.len(), 1, "{readings:?}");
        readings.into_iter().next().unwrap()
    }

    fn direct(product: u16, caps: Caps, lines: &[&str]) -> Reading {
        one(&fake::device(ASUS, product, caps, &script(lines)))
    }

    fn shared(product: u16, label: &str, lines: &[&str]) -> Vec<Reading> {
        all(&HidDevice { label: label.into(), ..fake::device_with(ASUS, product, &SHARED, &script(lines)) })
    }

    #[test]
    fn mice_give_a_percentage() {
        let cases = [
            (0x1a72, "00 12 07 00 00 4a 02 14 7a 0f 00 00 00", 74, Power::OnBattery),
            (0x1a1a, "00 12 07 00 00 3a 00 00 f5 0e", 58, Power::OnBattery),
            (0x1a24, "00 12 07 00 00 50 02 14 66 06", 80, Power::OnBattery),
            (0x1c5a, "00 12 07 00 00 2e 02 14 d7 0e 00 00 01", 46, Power::OnBattery),
            (0x1b63, "00 12 07 00 00 60 01 14 80 10 01 00 01", 96, Power::Charging),
            (0x1b16, "00 12 07 00 00 64 ff 14 73 10 00 00 00", 100, Power::Full),
        ];
        for (product, answer, level, power) in cases {
            let reading = direct(product, MICE, &["> 00 12 07", answer]);
            assert_eq!((reading.level, reading.power, reading.trust), (Some(level), power, Trust::Exact), "{reading:?}");
        }
    }

    /// Only the full Gladius II Wireless is real, the rest is made up.
    #[test]
    fn older_mice_count_quarters() {
        for (raw, level) in [("04", Some(100)), ("01", Some(25))] {
            let reading = direct(0x18a0, MICE, &["> 00 12 07", &format!("00 12 07 00 00 {raw}")]);
            assert_eq!((reading.level, reading.trust), (level, Trust::Steps));
        }
        for raw in ["00", "05", "0b", "ff"] {
            let reading = direct(0x1949, MICE, &["> 00 12 07", &format!("00 12 07 00 00 {raw}")]);
            assert_eq!(reading.level, None, "{raw}");
        }
    }

    /// As g-helper read one with 75 % that sleeps after ten minutes.
    #[test]
    fn the_strix_carry_has_its_level_in_another_place() {
        let mut device = fake::device(ASUS, 0x18b4, MICE, &script(&["> 00 12 07", "00 12 07 00 00 04 00 03"]));
        assert!(!supports(&device), "the interface is part of what identifies it");
        device.collections[0].interface = Some(1);
        let reading = one(&device);
        assert_eq!((reading.level, reading.power, reading.trust), (Some(75), Power::OnBattery, Trust::Steps));
    }

    /// Made up: its owner only told that everything works.
    #[test]
    fn the_md301_is_known_by_its_interface() {
        let mut device = fake::device(ASUS, 0x1cd5, MICE, &script(&["> 00 12 07", "00 12 07 00 00 32 00 00 00 00 01"]));
        device.collections[0].interface = Some(3);
        let reading = one(&device);
        assert_eq!((reading.id.as_str(), reading.level, reading.wired), ("0b05:1cd3", Some(50), true));
        device.collections[0].interface = Some(2);
        assert!(!supports(&device));
    }

    #[test]
    fn a_device_that_sleeps_or_is_silent_has_no_level() {
        let asleep = direct(0x1a1a, MICE, &["> 00 12 07", "00 ff aa", "> 00 12 07", "00 ff aa"]);
        let silent = direct(0x1a83, KEYBOARDS, &["> 00 12 01", "", "> 00 12 01", ""]);
        let zero = direct(0x1960, MICE, &["> 00 12 07", "00 12 07"]);
        for reading in [asleep, silent, zero] {
            assert_eq!((reading.level, reading.certain), (None, true), "{reading:?}");
        }
    }

    #[test]
    fn the_first_refusal_does_not_count() {
        let reading = direct(0x1a94, MICE, &["> 00 12 07", "00 ff aa", "> 00 12 07", "00 12 07 00 00 4a 02 14 7a 0f"]);
        assert_eq!(reading.level, Some(74));
    }

    #[test]
    fn answers_for_other_programs_are_skipped() {
        let reading = direct(
            0x1a94,
            MICE,
            &["> 00 12 07", "00 12 00 02 00 01", "00 50 03", "00 ff aa", "00 12 04 02", "00 12 07 00 00 4a 02 14 7a 0f"],
        );
        assert_eq!(reading.level, Some(74));
    }

    #[test]
    fn keyboards_give_a_percentage() {
        let cases = [
            (0x1a83, "00 12 01 00 00 00 4c 03 01 01 0a 4c 02 10", 76, Power::Charging),
            (0x1c10, "00 12 01 00 00 00 47 02 01 01 14", 71, Power::Charging),
            (0x196b, "00 12 01 00 00 00 59 ff 01 00 19 59 ad 10", 89, Power::OnBattery),
            (0x1a07, "00 12 01 00 00 00 47 04 01 00 0a 47 81", 71, Power::OnBattery),
            (0x1b04, "00 12 01 00 00 00 34 02 01 01 14 34 84 0f", 52, Power::Charging),
        ];
        for (product, answer, level, power) in cases {
            let reading = direct(product, KEYBOARDS, &["> 00 12 01", answer]);
            assert_eq!((reading.level, reading.power, reading.trust), (Some(level), power, Trust::Exact), "{reading:?}");
        }
    }

    /// It has a receiver of its own that is made like the shared ones.
    #[test]
    fn the_tx75_uses_the_keyboard_part_of_its_receiver() {
        let caps = [SHARED[0], Caps { output: 65, ..SHARED[1] }, SHARED[2]];
        let steps = script(&["> 02 12 01", "02 12 01 00 00 00 61 02 01 01 0a 00"]);
        let reading = one(&fake::device_with(ASUS, 0x1d6a, &caps, &steps));
        assert_eq!((reading.name.as_str(), reading.level, reading.power), ("ASUS TX75 Analog", Some(97), Power::Charging));
        assert!(reading.certain);
    }

    #[test]
    fn the_first_falchion_only_knows_tens() {
        let reading = direct(0x193c, KEYBOARDS, &["> 00 12 01", "00 12 01 00 00 00 02 02 01 01 02 14 f0 0e"]);
        assert_eq!((reading.level, reading.power, reading.trust), (Some(20), Power::Charging, Trust::Steps));
        assert_eq!((reading.id.as_str(), reading.wired), ("0b05:193e", true));
    }

    #[test]
    fn an_omni_receiver_has_a_keyboard_and_a_mouse() {
        let readings = shared(
            0x1ace,
            "ROG OMNI RECEIVER",
            &[
                "> 01 a0 00 00",
                "01 a0 00 02 00 06 1b 02 04 65 1b 03 05",
                "> 02 12 01",
                "02 12 01 00 00 00 42 02 01 00 14 42 27 0f",
                "> 03 12 07",
                "03 51 31",
                "03 12 07 00 00 64 ff 1e 43 10",
            ],
        );
        let [keyboard, mouse] = &readings[..] else { panic!("{readings:?}") };
        assert_eq!((keyboard.name.as_str(), keyboard.level), ("ASUS ROG Falchion RX Low Profile", Some(66)));
        assert_eq!((keyboard.kind, keyboard.trust), (Kind::Keyboard, Trust::Exact));
        assert_eq!((mouse.name.as_str(), mouse.level, mouse.power), ("ASUS ROG Harpe Ace Mini", Some(100), Power::OnBattery));
        // The same as on the cable.
        assert_eq!(mouse.id, direct(0x1b63, MICE, &["> 00 12 07", "00 12 07 00 00 60"]).id);
    }

    #[test]
    fn what_is_paired_and_off_is_still_listed() {
        let readings = shared(
            0x1ace,
            "ROG OMNI RECEIVER",
            &[
                "> 01 a0 00 00",
                "01 a0 00 02 00 85 1a 02 04 94 1a 03 05",
                "> 02 12 01",
                "02 ff aa",
                "> 02 12 01",
                "02 ff aa",
                "> 03 12 07",
                "03 ff aa",
                "> 03 12 07",
                "03 ff aa",
            ],
        );
        let shown: Vec<_> = readings.iter().map(|r| (r.name.as_str(), r.level, r.certain)).collect();
        assert_eq!(shown, [("ASUS ROG Azoth", None, true), ("ASUS ROG Harpe Ace Aim Lab Edition", None, true)]);
    }

    #[test]
    fn an_omni_receiver_with_nothing_paired_is_not_a_device() {
        assert!(shared(0x1ace, "ROG OMNI RECEIVER", &["> 01 a0 00 00", "01 a0 00 00 00"]).is_empty());
        assert!(shared(0x1ace, "ROG OMNI RECEIVER", &["> 01 a0 00 00", "", "> 01 a0 00 00", ""]).is_empty());
    }

    /// The numbers are made up: they stand for models that come out later.
    #[test]
    fn unknown_models_are_shown_once_they_answer() {
        let readings = shared(
            0x1ace,
            "ROG OMNI RECEIVER",
            &[
                "> 01 a0 00 00",
                "01 a0 00 02 00 02 20 02 04 01 20 03 05",
                "> 02 12 01",
                "02 12 01 00 00 00 54 02 01 00 14 54 2f 10",
                "> 03 12 07",
                "03 12 07 00 00 37 02 0a ed 0e 00 00 01",
            ],
        );
        let shown: Vec<_> = readings.iter().map(|r| (r.id.as_str(), r.name.as_str(), r.level, r.certain)).collect();
        assert_eq!(
            shown,
            [("0b05:2002", "ASUS ROG keyboard", Some(84), false), ("0b05:2001", "ASUS ROG mouse", Some(55), false)]
        );
    }

    #[test]
    fn a_speednova_receiver_may_only_have_a_keyboard() {
        let readings = shared(
            0x1ad0,
            "ROG SPEEDNOVA 8K RECEIVER",
            &["> 01 a0 00 00", "01 a0 00 01 00 12 1c 02 04", "> 02 12 01", "02 12 01 00 00 00 24 02 01 00 14 24"],
        );
        assert_eq!((readings.len(), readings[0].name.as_str(), readings[0].level), (1, "ASUS ROG Azoth 96 HE", Some(36)));
    }

    /// The number of the Harpe II Ace in the list was never captured, so it has to work without it.
    #[test]
    fn a_speednova_receiver_comes_with_a_harpe() {
        let labels = [
            ("ROG SPEEDNOVA 8K RECEIVER", "ASUS ROG Harpe II Ace", "0b05:1c6b"),
            ("ROG HARPE II EXTREME EDITION 20", "ASUS ROG Harpe II Extreme Edition 20", "0b05:1d7c"),
        ];
        for (label, name, id) in labels {
            let answer = ["> 03 12 07", "03 12 07 00 00 35 02 14 fd 0e"];
            let no_list = ["> 01 a0 00 00", "01 ff aa", "", "> 01 a0 00 00", ""];
            let other_number = ["> 01 a0 00 00", "01 a0 00 01 00 01 20 03 05"];
            for start in [&no_list[..], &other_number[..]] {
                let readings = shared(0x1ad0, label, &[start, &answer].concat());
                let reading = &readings[0];
                assert_eq!((reading.name.as_str(), reading.id.as_str(), reading.level), (name, id, Some(53)));
                assert!(!reading.certain);
            }
        }
        let expected =
            shared(0x1ad0, labels[0].0, &["> 01 a0 00 00", "01 a0 00 01 00 6b 1c 03 05", "> 03 12 07", "03 12 07 00 00 35"]);
        assert!(expected[0].certain);
    }

    /// They have the collections of the shared receivers. No answer of theirs is known, so this one is of another mouse.
    #[test]
    fn newer_receivers_are_only_asked_for_their_mouse() {
        for (product, label, name) in [
            (0x1e32, "ROG HARPE II ACE MINI", "ASUS ROG Harpe II Ace Mini"),
            (0x2003, "ROG GLADIUS V", "ASUS ROG GLADIUS V"),
            (0x2004, "", "ASUS ROG mouse"),
        ] {
            let readings = shared(product, label, &["> 03 12 07", "03 12 07 00 00 3d 02 14 ff 0e"]);
            assert_eq!((readings.len(), readings[0].name.as_str(), readings[0].level), (1, name, Some(61)));
            assert_eq!((readings[0].id.clone(), readings[0].certain), (id_of(ASUS, product), false));
        }
    }

    #[test]
    fn headsets_tell_the_charger_apart() {
        let pelta = direct(0x1b84, HEADSETS, &["> cc 12 07", "cc 12 07 00 00 05 35 14 01", "> cc 12 08", "cc 12 08"]);
        assert_eq!((pelta.level, pelta.power, pelta.kind), (Some(53), Power::OnBattery, Kind::Headset));
        // This one also has what the receiver sends on its own when something changes.
        let delta = direct(
            0x1afa,
            HEADSETS,
            &["> cc 12 07", "cc 12 0e", "cc 12 09 00 00 4a", "cc 12 07 00 00 05 2c", "> cc 12 08", "cc 12 08 00 00 01"],
        );
        assert_eq!((delta.level, delta.power), (Some(44), Power::Charging));
        let asleep = direct(0x1b84, HEADSETS, &["> cc 12 07", "cc 12 07 00 00 ff aa", "> cc 12 07", "cc 12 07 00 00 ff aa"]);
        let not_yet = direct(0x1b84, HEADSETS, &["> cc 12 07", "cc 12 07 00 00 05 fe"]);
        assert_eq!((asleep.level, not_yet.level), (None, None));
    }

    #[test]
    fn earbuds_show_the_one_with_less_left() {
        let speednova = direct(0x1ad3, HEADSETS, &["> cc 12 07", "cc 12 07 00 00 0a 40 3d 24", "> cc 12 08", "cc 12 08"]);
        assert_eq!((speednova.level, speednova.power), (Some(61), Power::OnBattery));
        let open = direct(0x1cac, HEADSETS, &["> cc 12 12", "cc 12 12 00 00 4c 4b 63", "> cc 12 11", "cc 12 11"]);
        assert_eq!((open.level, open.power), (Some(75), Power::OnBattery));
        // Made up: one in the case, charging, and the other lost.
        let single = direct(0x1cac, HEADSETS, &["> cc 12 12", "cc 12 12 00 00 28 00 63", "> cc 12 11", "cc 12 11 00 00 01"]);
        assert_eq!((single.level, single.power), (Some(40), Power::Charging));
        let unknown = direct(0x1cac, HEADSETS, &["> cc 12 12", "cc 12 12 00 00 28 28 63", "> cc 12 11", "cc 12 11 00 00 ff"]);
        assert_eq!((unknown.level, unknown.power), (Some(40), Power::OnBattery));
        let none = direct(0x1cac, HEADSETS, &["> cc 12 12", "cc 12 12 00 00 00 ff 63"]);
        assert_eq!(none.level, None);
    }

    #[test]
    fn gear_link_headsets_keep_their_own_keys_and_offsets() {
        for pid in [0x1e1b, 0x1e1d] {
            let r = direct(pid, HEADSETS, &["> cc 12 07", "cc 12 07 00 00 03 35", "> cc 12 08", "cc 12 08 00 00 01"]);
            assert_eq!((r.id.as_str(), r.wired, r.certain), ("0b05:1e1b", pid == 0x1e1d, false));
            assert_eq!((r.level, r.power), (Some(53), Power::Charging));
        }
        let frames = ["> cc 12 12", "cc 12 07 00 00 20 60", "cc 12 12 00 00 4c 30 25", "> cc 12 11", "cc 12 11 00 00 02"];
        let delta = direct(0x1de5, HEADSETS, &frames);
        let cetra = direct(0x1d18, HEADSETS, &frames);
        assert_eq!((delta.level, delta.power, delta.certain), (Some(76), Power::OnBattery, false));
        assert_eq!((cetra.level, cetra.power, cetra.certain), (Some(48), Power::Charging, false));
        assert_eq!(direct(0x1de5, HEADSETS, &["> cc 12 12", "cc 12 12 00 00 fe 33"]).level, None);
    }

    #[test]
    fn strix_go_variants_wait_for_a_valid_voltage() {
        let steps = features(&["> ff 08 00 fd 04 12 f1 03 52 01", "ff 1b 05 fe 12 04 1f 14 01 0a 01 1e 0f"]);
        for (pid, id) in [(0x194f, "0b05:194f"), (0x18d7, "0b05:18d6")] {
            let r = one(&fake::device(ASUS, pid, Caps { feature: 64, ..HEADSETS }, &steps));
            assert_eq!((r.id.as_str(), r.wired, r.certain), (id, pid == 0x18d7, false));
            assert_eq!((r.level, r.power, r.trust), (Some(25), Power::Charging, Trust::Steps));
        }
    }

    #[test]
    fn azoth_alias_is_only_a_speednova_keyboard_slot() {
        let lines = ["> 01 a0 00 00", "01 a0 00 01 00 c3 1e 02 04", "> 02 12 01", "02 12 01 00 00 00 51 02 01 00 14 51"];
        let r = shared(SPEEDNOVA, "", &lines).remove(0);
        assert_eq!((r.id.as_str(), r.certain, r.level), ("0b05:1c12", false, Some(81)));
        assert!(!supports(&fake::device(ASUS, 0x1ec3, KEYBOARDS, &[])));
    }

    #[test]
    fn the_delta_s_does_not_number_its_reports() {
        let reading = direct(0x1a31, KEYBOARDS, &["> 00 12 07", "00 12 07 00 00 02 5f"]);
        assert_eq!((reading.level, reading.power, reading.kind), (Some(95), Power::OnBattery, Kind::Headset));
    }

    #[test]
    fn the_strix_go_gives_its_voltage() {
        const QUESTION: &str = "> ff 08 00 fd 04 12 f1 03 52 01";
        const OLD: &str = "ff 01 00 fe 12 04 1f 14 01 03 05 7f 0e 40 12 01 01 17 25 05 20 b4 00";
        let caps = Caps { feature: 64, ..HEADSETS };
        let ask = |lines: &[&str]| one(&fake::device(ASUS, 0x18d6, caps, &features(lines)));
        // 3744 mV on battery and 3870 mV on the charger: ASUS's program said 50 and 25 %.
        let battery = ask(&[QUESTION, OLD, QUESTION, "ff 1b 05 fe 12 04 1f 14 01 03 05 a0 0e 40 12 01"]);
        assert_eq!((battery.level, battery.power, battery.trust), (Some(50), Power::OnBattery, Trust::Steps));
        let charging = ask(&[QUESTION, "ff 1b 05 fe 12 04 1f 14 01 0a 01 1e 0f 40 12 01"]);
        assert_eq!((charging.level, charging.power), (Some(25), Power::Charging));
        let off = ask(&[QUESTION, OLD, QUESTION, OLD, QUESTION, "ff 01"]);
        assert_eq!((off.level, off.certain), (None, true));
    }

    #[test]
    fn the_tuf_h3_has_its_own_question() {
        const QUESTION: &str = "> ff 07 00 fd 04 0c f1 02 01 00";
        // ASUS's program said 75 % at 3904 and 3919 mV, 100 % at 3970 mV and 75 % charging at some 3950 mV.
        for (state, millivolts, level, power) in [
            ("03", "40 0f", 75, Power::OnBattery),
            ("03", "4f 0f", 75, Power::OnBattery),
            ("03", "82 0f", 100, Power::OnBattery),
            ("05", "6e 0f", 75, Power::Charging),
        ] {
            let answer = format!("ff 12 05 fe 0c 04 1f 0b 01 {state} 05 {millivolts}");
            let caps = Caps { feature: 64, ..HEADSETS };
            let reading = one(&fake::device(ASUS, 0x1963, caps, &features(&[QUESTION, &answer])));
            assert_eq!((reading.level, reading.power, reading.trust), (Some(level), power, Trust::Steps), "{answer}");
        }
    }

    #[test]
    fn no_number_is_twice_in_the_tables() {
        let mut seen = HashSet::new();
        let models = FAMILIES.iter().flat_map(|family| family.models);
        for number in models.flat_map(|m| [m.0, m.1]).chain(SAME.iter().map(|s| s.0)).filter(|n| *n != 0) {
            assert!(seen.insert(number), "{number:04x}");
        }
        assert!(SAME.iter().all(|(_, usual)| seen.contains(usual)));
    }

    /// These have no battery, although many have the same collections as the wireless ones.
    #[test]
    fn devices_with_a_wire_are_left_alone() {
        const MICE_WITH_WIRE: &[u16] = &[
            0x1845, 0x1846, 0x1847, 0x185b, 0x1877, 0x1890, 0x1891, 0x1898, 0x18b1, 0x18cd, 0x18dd, 0x18e1, 0x1910, 0x1956,
            0x1958, 0x195c, 0x197b, 0x19d2, 0x1a03, 0x1a88, 0x1a9b, 0x1c7f, 0x1c8f,
        ];
        const KEYBOARDS_WITH_WIRE: &[u16] = &[
            0x184d, 0x1875, 0x18af, 0x18cf, 0x1945, 0x194b, 0x1951, 0x19fc, 0x19fe, 0x1a05, 0x1a55, 0x1a64, 0x1ab3, 0x1ab5,
            0x1b12, 0x1b30, 0x1b3a, 0x1b7e, 0x1c5e, 0x1c60, 0x1c7d, 0x1d68,
        ];
        const HEADSETS_WITH_WIRE: &[u16] = &[0x1943, 0x195b, 0x1965];
        for (products, caps) in [(MICE_WITH_WIRE, MICE), (KEYBOARDS_WITH_WIRE, KEYBOARDS), (HEADSETS_WITH_WIRE, HEADSETS)] {
            for product in products {
                assert!(!supports(&fake::device(ASUS, *product, caps, &[])), "{product:04x}");
            }
        }
    }

    #[test]
    fn everything_else_is_left_alone() {
        let mouse = fake::device(ASUS, 0x1a94, MICE, &[]);
        assert!(supports(&mouse));
        assert!(!supports(&HidDevice { bus: Bus::Bluetooth, ..mouse.clone() }));
        assert!(!supports(&HidDevice { vendor: 0x046d, ..mouse }));
        // The right product with something else than the collection that is asked.
        for caps in [KEYBOARDS, HEADSETS, Caps { input: 64, ..MICE }, Caps { usage: 2, ..MICE }, Caps { feature: 65, ..MICE }] {
            assert!(!supports(&fake::device(ASUS, 0x1a94, caps, &[])), "{caps:?}");
        }
        assert!(!supports(&fake::device_with(ASUS, 0x1ace, &SHARED[..2], &[])));
    }
}
