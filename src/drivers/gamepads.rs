//! Game controllers: PlayStation, Xbox, Nintendo Switch, Steam and the wireless ones of other brands.
//!
//! A game may be using the controller at the same time, so there are only three ways:
//!
//! - **Xbox** controllers belong to XInput, which knows their level in four steps. `system.rs`
//!   asks it and [`xbox`] makes the readings. Their HID collection is never read: XInput would
//!   lose the controller (HaloBattery #461).
//! - **Listening.** PlayStation, Switch, Steam and some 8BitDo controllers put the level in the
//!   reports that they send all the time. Nothing is sent to them, and the handle could not do it.
//!   Over bluetooth a PlayStation or a Switch controller begins with short reports without level.
//!   An order makes it send the long ones, but then many games stop seeing it until it is turned
//!   off (BatteryHub #906 and #1436, HaloBattery #96), so the order is never given: the level
//!   shows when Steam or a game has given it.
//! - **Asking.** The receivers of other brands pose as a wired Xbox controller, which has no level,
//!   but have another collection where the program of the brand asks for the battery. Each one
//!   gets that same question, which does not change anything and leaves the game's collection alone.
//!
//! Sources:
//! - Linux, <https://github.com/torvalds/linux/tree/master/drivers/hid>: `hid-playstation.c`
//!   (written by Sony), `hid-sony.c`, `hid-nintendo.c` and `hid-steam.c`
//! - SDL, <https://github.com/libsdl-org/SDL/tree/main/src/joystick/hidapi>
//! - BatteryHub, <https://github.com/krisgfx9/Wireless-Device-Battery-Monitor> and
//!   <https://github.com/ferloom/Wireless-Device-Battery-Monitor> (`src/drivers`)
//! - HaloBattery, <https://github.com/HeyOkay/HaloBattery/blob/main/docs/protocols.md>
//! - battray, <https://github.com/MertBak/battray> (`src/providers/vendor_gamepads.rs`)
//! - VigilWatt, <https://github.com/evren-oct/vigil-watt> (`docs/hardware/brands`)

use super::{Driver, id_of, name_or, slot_id};
use crate::hid::{Access, Bus, Caps, Collection, HidDevice, Port, ask, wait_for};
use crate::model::{Kind, Power, Reading, Trust};
use std::time::{Duration, Instant};

pub const DRIVER: Driver = Driver { name: "gamepads", supports: |d| find(d).is_some() || is_steam(d), read };

/// Level in percent, if it gives one, and what the battery is doing.
type State = (Option<u8>, Power);

/// How a family of controllers tells its level.
struct Way {
    access: Access,
    /// Recognises the collection to use.
    channel: fn(&Caps) -> bool,
    read: fn(&mut dyn Port, Bus) -> Option<State>,
    trust: Trust,
    /// Windows does not know the level of these over bluetooth, so they are listened to there too.
    bluetooth: bool,
}

/// What most of the ways have in common.
const LISTEN: Way = Way { access: Access::Listen, channel: |_| false, read: |_, _| None, trust: Trust::Steps, bluetooth: false };
const ASK: Way = Way { access: Access::Talk, trust: Trust::Exact, ..LISTEN };

struct Pad {
    vendor: u16,
    product: u16,
    /// The same controller connected in another way has another number. This one is its identity.
    identity: (u16, u16),
    /// It is the controller on its cable.
    cable: bool,
    /// Shown as "off" when it does not answer. The others wait until they have given a level.
    certain: bool,
    kind: Kind,
    /// Empty when several models share the number: the device has to say its name.
    name: &'static str,
    way: &'static Way,
}

const fn pad(vendor: u16, product: u16, name: &'static str, way: &'static Way) -> Pad {
    Pad { vendor, product, identity: (vendor, product), cable: false, certain: true, kind: Kind::Gamepad, name, way }
}

impl Pad {
    /// Another number of a controller that is already in the table.
    const fn same_as(self, identity: u16) -> Pad {
        Pad { identity: (self.vendor, identity), ..self }
    }

    const fn cable_of(self, identity: u16) -> Pad {
        Pad { cable: true, ..self.same_as(identity) }
    }

    const fn unsure(self) -> Pad {
        Pad { certain: false, ..self }
    }

    const fn keyboard(self) -> Pad {
        Pad { kind: Kind::Keyboard, ..self }
    }
}

const PADS: &[Pad] = &[
    // Sony
    pad(0x054c, 0x0ce6, "Sony DualSense", &DUALSENSE),
    pad(0x054c, 0x0df2, "Sony DualSense Edge", &DUALSENSE),
    pad(0x054c, 0x09cc, "Sony DualShock 4", &DUALSHOCK).unsure(), // controllers of other brands pose as this one
    pad(0x054c, 0x05c4, "Sony DualShock 4", &DUALSHOCK).same_as(0x09cc).unsure(),
    pad(0x054c, 0x0ba0, "Sony DualShock 4", &DUALSHOCK_RECEIVER).same_as(0x09cc),
    // Other brands for PlayStation 5
    pad(0x1532, 0x100c, "Razer Wolverine V2 Pro", &PS5_RECEIVER),
    pad(0x1532, 0x100b, "Razer Wolverine V2 Pro", &PS5_CABLE).cable_of(0x100c),
    pad(0x1532, 0x1026, "Razer Raiju V3 Pro", &PS5_RECEIVER),
    pad(0x1532, 0x1024, "Razer Raiju V3 Pro", &PS5_CABLE).cable_of(0x1026),
    pad(0x0e6f, 0x0249, "PDP Riffmaster", &PS5_RECEIVER),
    pad(0x3651, 0x5600, "CRKD Gibson SG", &PS5_RECEIVER),
    pad(0x3651, 0x1600, "CRKD Gibson SG", &PS5_CABLE).cable_of(0x5600),
    // Nintendo. On USB they are silent until a program starts them.
    pad(0x057e, 0x2009, "Nintendo Switch Pro Controller", &SWITCH).unsure(),
    pad(0x057e, 0x2006, "Nintendo Joy-Con (L)", &SWITCH).unsure(),
    pad(0x057e, 0x2007, "Nintendo Joy-Con (R)", &SWITCH).unsure(),
    pad(0x057e, 0x2017, "Nintendo SNES Controller", &SWITCH).unsure(),
    pad(0x057e, 0x2019, "Nintendo 64 Controller", &SWITCH).unsure(),
    // 8BitDo. The receiver changes its number while the controller is off or on its dock.
    pad(0x2dc8, 0x310b, "8BitDo Ultimate 2 Wireless", &ULTIMATE_2),
    pad(0x2dc8, 0x6012, "8BitDo Ultimate 2 Wireless", &ULTIMATE_2_DIRECT_INPUT).same_as(0x310b),
    pad(0x2dc8, 0x6013, "8BitDo Ultimate 2 Wireless", &NOBODY).same_as(0x310b).unsure(),
    pad(0x2dc8, 0x6009, "8BitDo Pro 3", &PRO_3),
    pad(0x2dc8, 0x2069, "8BitDo Ultimate 3C+", &ULTIMATE_3C),
    pad(0x2dc8, 0x207d, "8BitDo Ultimate 3C+", &NOBODY).same_as(0x2069).unsure(),
    pad(0x2dc8, 0x202e, "8BitDo Retro 87 Mechanical Keyboard", &RETRO_87_RECEIVER).keyboard(),
    pad(0x2dc8, 0x2028, "8BitDo Retro 87 Mechanical Keyboard", &RETRO_87_CABLE).cable_of(0x202e).keyboard(),
    // GameSir
    pad(0x3537, 0x1098, "GameSir Nova", &NOVA),
    pad(0x3537, 0x100f, "GameSir Nova", &NOVA).cable_of(0x1098),
    pad(0x3537, 0x1040, "GameSir Nova Lite", &NOVA).unsure(),
    pad(0x3537, 0x10bd, "GameSir Nova Vision", &NOVA),
    pad(0x3537, 0x1141, "GameSir Nova Vision", &NOVA).cable_of(0x10bd).unsure(),
    pad(0x3537, 0x10be, "GameSir T3XS", &NOVA).unsure(),
    pad(0x3537, 0x105a, "GameSir T3XS", &NOVA).cable_of(0x10be).unsure(),
    pad(0x3537, 0x103e, "", &SUPER_NOVA),
    pad(0x3537, 0x100e, "", &SUPER_NOVA).cable_of(0x103e),
    pad(0x3537, 0x1050, "GameSir Tarantula Pro", &SUPER_NOVA).unsure(),
    pad(0x3537, 0x100b, "GameSir Cyclone 2", &GAMESIR_CONNECT),
    pad(0x3537, 0x0575, "GameSir Cyclone 2", &GAMESIR_CONNECT).cable_of(0x100b),
    pad(0x3537, 0x1035, "GameSir G7 Pro 8K", &GAMESIR_CONNECT).unsure(),
    pad(0x3537, 0x10b9, "GameSir G7 Pro 8K", &GAMESIR_CONNECT),
    pad(0x3537, 0x10b7, "GameSir G7 Pro 8K", &GAMESIR_CONNECT).cable_of(0x10b9),
    pad(0x3537, 0x10c6, "GameSir G7 Pro 8K", &GAMESIR_CONNECT),
    pad(0x3537, 0x10c5, "GameSir G7 Pro 8K", &GAMESIR_CONNECT).cable_of(0x10c6),
    pad(0x3537, 0x10c8, "GameSir G7 Pro 8K", &GAMESIR_CONNECT),
    pad(0x3537, 0x10c7, "GameSir G7 Pro 8K", &GAMESIR_CONNECT).cable_of(0x10c8),
    pad(0x3537, 0x10ca, "GameSir G7 Pro 8K", &GAMESIR_CONNECT),
    pad(0x3537, 0x10c9, "GameSir G7 Pro 8K", &GAMESIR_CONNECT).cable_of(0x10ca),
    pad(0x3537, 0x10cc, "GameSir G7 Pro 8K", &GAMESIR_CONNECT),
    pad(0x3537, 0x10cb, "GameSir G7 Pro 8K", &GAMESIR_CONNECT).cable_of(0x10cc),
    pad(0x3537, 0x10ce, "GameSir G7 Pro 8K", &GAMESIR_CONNECT),
    pad(0x3537, 0x10cd, "GameSir G7 Pro 8K", &GAMESIR_CONNECT).cable_of(0x10ce),
    pad(0x3537, 0x10fe, "GameSir G7 Pro 8K", &GAMESIR_CONNECT),
    pad(0x3537, 0x10fd, "GameSir G7 Pro 8K", &GAMESIR_CONNECT).cable_of(0x10fe),
    // Flydigi. The cable and the receiver have the same number.
    pad(0x37d7, 0x2401, "Flydigi Vader 5 Pro", &VADER_5),
    pad(0x37d7, 0x2501, "Flydigi Apex 5", &APEX_5),
    pad(0x37d7, 0x2502, "Flydigi Apex 6", &APEX_6),
    // BEITONG
    pad(0x20bc, 0x5191, "BEITONG KP20", &BEITONG),
    pad(0x20bc, 0x5190, "BEITONG KP20", &BEITONG).cable_of(0x5191),
    pad(0x20bc, 0x5159, "BEITONG KP20D", &BEITONG_KP20D),
    pad(0x20bc, 0x5158, "BEITONG KP20D", &BEITONG).cable_of(0x5159),
    pad(0x20bc, 0x5128, "BEITONG KP20", &BEITONG_CIPHERED),
    pad(0x20bc, 0x515c, "BEITONG KP40D", &BEITONG),
    pad(0x20bc, 0x5130, "BEITONG KP70", &BEITONG),
    // Others
    pad(0x0b05, 0x1c92, "ASUS ROG Raikiri II", &RAIKIRI),
    // https://github.com/phifogg/squire-gear/issues/101#issuecomment-8038753775
    pad(0x0b05, 0x1c91, "ASUS ROG Raikiri II", &RAIKIRI).cable_of(0x1c92),
    pad(0x4131, 0x3519, "LeadJoy Controller", &LEADJOY),
    pad(0x413d, 0x2131, "ATK Battle Axe", &AXE).unsure(),
    Pad { identity: (0x413d, 0x2131), cable: true, ..pad(0x373b, 0x10fc, "ATK Battle Axe", &AXE).unsure() },
    pad(0x413d, 0x2104, "BIGBIG WON Controller", &BIGBIG_WON),
    pad(0xe2b7, 0x122c, "MOJHON Controller", &MOJHON),
];

fn find(device: &HidDevice) -> Option<&'static Pad> {
    let pad = PADS.iter().find(|p| device.is(p.vendor, p.product))?;
    let reachable = match device.bus {
        Bus::Usb => true,
        Bus::Bluetooth => pad.way.bluetooth,
        Bus::Virtual => false,
    };
    let right = match (pad.vendor, pad.product) {
        // An Ultimate 3-mode controller has the number of this keyboard.
        (0x2dc8, 0x202e) => device.has(|c| (c.caps.page, c.caps.usage) == (0x01, 0x06)),
        // And a dock of the G7 Pro 8K the one of this controller (BatteryHub #1053).
        (0x3537, 0x0575) => device.label.to_lowercase().contains("cyclone"),
        // Other brands use the same receiver (myfinder-device-battery #2421).
        (0x413d, 0x2131) => device.label.split(|c: char| !c.is_ascii_alphanumeric()).any(|s| s.eq_ignore_ascii_case("ATK")),
        // ViGEm, which DS4Windows uses, makes a "Virtual DualShock 4 Controller".
        _ => !device.label.starts_with("Virtual"),
    };
    (reachable && right && device.has(|c| pad.uses(c))).then_some(pad)
}

impl Pad {
    fn uses(&self, collection: &Collection) -> bool {
        let interface = match (self.vendor, self.product) {
            (0x0b05, 0x1c91) => collection.interface == Some(4),
            (0x413d, 0x2131) => collection.interface == Some(1),
            _ => true,
        };
        interface && (self.way.channel)(&collection.caps) && !collection.is_xinput()
    }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    if is_steam(device) {
        return steam(device);
    }
    let Some(pad) = find(device) else { return Vec::new() };
    let state = device.open(pad.way.access, |c| pad.uses(c)).and_then(|mut port| (pad.way.read)(&mut *port, device.bus));
    if state.is_none() && pad.way.bluetooth && device.bus == Bus::Bluetooth {
        // It is on, but its short reports have no level: there is nothing to say.
        return Vec::new();
    }
    let name = if pad.name.is_empty() { name_or(device, "GameSir") } else { pad.name.to_string() };
    let cable = pad.cable || pad.way.bluetooth && device.bus == Bus::Usb;
    let mut reading = Reading::new(id_of(pad.identity.0, pad.identity.1), name, pad.kind).wired(cable);
    reading.certain = pad.certain;
    if let Some((level, power)) = state {
        reading = reading.power(power).trust(if power == Power::Full { Trust::Exact } else { pad.way.trust });
        reading.level = level;
    }
    vec![reading]
}

// ---- helpers

fn is(caps: &Caps, page: u16, usage: u16, input: u16, output: u16) -> bool {
    (caps.page, caps.usage, caps.input, caps.output) == (page, usage, input, output)
}

/// The collection that games use.
fn is_gamepad(caps: &Caps) -> bool {
    caps.page == 0x01 && matches!(caps.usage, 0x04 | 0x05)
}

/// A percentage that can be true. A battery at zero cannot answer, so a zero means "I do not know".
fn percent(value: u8) -> Option<u8> {
    (1..=100).contains(&value).then_some(value)
}

fn charging(level: u8, plugged: bool) -> State {
    (Some(level), if plugged { Power::Charging } else { Power::OnBattery })
}

/// The same for the controllers that are full when they get to 100 %. Others get there before.
fn charging_until_full(level: u8, plugged: bool) -> State {
    if plugged && level == 100 { (Some(level), Power::Full) } else { charging(level, plugged) }
}

/// Controllers send hundreds of reports per second, so a short while is enough.
fn listen(port: &mut dyn Port, accept: &mut dyn FnMut(&[u8]) -> Option<State>) -> Option<State> {
    wait_for(port, Duration::from_millis(350), accept)
}

/// The receiver may have to ask the controller first, or the question may get lost: twice.
fn question(port: &mut dyn Port, request: &[u8], accept: &dyn Fn(&[u8]) -> Option<State>) -> Option<State> {
    const TIME: Duration = Duration::from_millis(450);
    ask(port, request, TIME, accept).or_else(|| ask(port, request, TIME, accept))
}

/// Receiver without its controller. There is nobody to ask.
const NOBODY: Way = Way { channel: |c| matches!(c.page, 0xff7a | 0xffa0) && c.usage == 0x01, ..LISTEN };

// ---- PlayStation

const DUALSENSE: Way = Way {
    channel: |c| is_gamepad(c) && matches!(c.input, 64 | 78),
    read: |port, bus| listen(port, &mut |r| dualsense(sony(r, bus, 0x31, 2)?[52])),
    bluetooth: true,
    ..LISTEN
};

const DUALSHOCK: Way = Way {
    channel: |c| is_gamepad(c) && (c.input == 64 || c.input >= 78),
    read: |port, bus| {
        listen(port, &mut |r| {
            let status = sony(r, bus, 0x11, 3)?[29];
            match bus {
                // A real one on USB says that it is plugged in. If it does not, it is a controller of
                // another brand that poses as a DualShock 4, and the level is anyone's guess.
                Bus::Usb if status & 0x10 == 0 => None,
                // The report may carry sound only.
                Bus::Bluetooth if r[1] & 0x80 == 0 => None,
                _ => dualshock(status),
            }
        })
    },
    bluetooth: true,
    ..LISTEN
};

const DUALSHOCK_RECEIVER: Way = Way {
    channel: |c| is_gamepad(c) && c.input == 64,
    // The receiver sends reports all the time, and says in one bit that there is no controller.
    read: |port, bus| listen(port, &mut |r| sony(r, bus, 0, 0).filter(|r| r[30] & 0x04 == 0).and_then(|r| dualshock(r[29]))),
    ..LISTEN
};

/// The part of a report that is the same in both connections, which has at least 63 bytes. Over
/// bluetooth the long report has another number, some bytes more in front and a checksum at the
/// end. The short one has the number of the USB report and Windows fills it up with zeros: it would
/// pass for an empty battery.
fn sony(report: &[u8], bus: Bus, long: u8, header: usize) -> Option<&[u8]> {
    if bus == Bus::Usb {
        return (report.len() == 64 && report[0] == 0x01).then(|| &report[1..]);
    }
    let (data, sum) = report.get(..78)?.split_at(74);
    (data[0] == long && sum == sony_sum(data)).then(|| &data[header..])
}

/// CRC-32 of the report with a 0xA1 in front.
fn sony_sum(data: &[u8]) -> [u8; 4] {
    let sum = [0xa1].iter().chain(data).fold(!0u32, |sum, byte| {
        (0..8).fold(sum ^ *byte as u32, |sum, _| if sum & 1 == 1 { sum >> 1 ^ 0xedb8_8320 } else { sum >> 1 })
    });
    (!sum).to_le_bytes()
}

/// The level comes in tens and Sony shows the middle of each one: 7 is from 70 to 79 %.
fn tens(value: u8) -> u8 {
    (value * 10 + 5).min(100)
}

fn dualsense(status: u8) -> Option<State> {
    match (status >> 4, status & 0x0f) {
        (plugged @ 0..=1, level @ 0..=10) => Some(charging(tens(level), plugged == 1)),
        (2, level) if level != 0x0c => Some((Some(100), Power::Full)),
        _ => None, // too hot, too cold or broken, and 0x0C is how other brands say that they do not know
    }
}

fn dualshock(status: u8) -> Option<State> {
    match (status & 0x10 != 0, status & 0x0f) {
        (plugged, level @ 0..=10) => Some(charging(tens(level), plugged)),
        (true, 11) => Some((Some(100), Power::Full)),
        _ => None, // it cannot charge
    }
}

/// PlayStation 5 controllers of other brands have the level in another place.
const PS5_CABLE: Way = Way {
    channel: |c| is_gamepad(c) && c.input == 64,
    read: |port, bus| listen(port, &mut |r| dualsense(sony(r, bus, 0, 0)?[29])),
    ..LISTEN
};

const PS5_RECEIVER: Way = Way {
    // Without the controller the receiver repeats the last report, so the counter has to move.
    read: |port, bus| {
        let mut last: Option<Vec<u8>> = None;
        listen(port, &mut |r| {
            let report = sony(r, bus, 0, 0)?;
            let counter = &report[11..15];
            let alive = last.as_deref().is_some_and(|last| last != counter);
            last = Some(counter.to_vec());
            if alive { dualsense(report[29]) } else { None }
        })
    },
    ..PS5_CABLE
};

// ---- Nintendo Switch

const SWITCH: Way =
    Way { channel: is_gamepad_with_long_reports, read: |port, _| listen(port, &mut switch), bluetooth: true, ..LISTEN };

/// The collection that Windows makes for Xbox controllers has reports of 15 or 16 bytes.
fn is_gamepad_with_long_reports(caps: &Caps) -> bool {
    is_gamepad(caps) && caps.input > 16
}

/// Five levels, from empty to full, and one bit for the charger.
fn switch(report: &[u8]) -> Option<State> {
    let [0x21 | 0x30 | 0x31, _, status, ..] = *report else { return None };
    let level = status >> 5;
    (level <= 4).then(|| charging_until_full(level * 25, status & 0x10 != 0))
}

// ---- Steam

fn is_steam(device: &HidDevice) -> bool {
    let known = device.vendor == 0x28de && matches!(device.product, 0x1142 | 0x1304 | 0x1305);
    known && device.bus == Bus::Usb && device.has(is_steam_slot)
}

/// The puck has another collection like these, with usage 2, for its charging contacts.
fn is_steam_slot(collection: &Collection) -> bool {
    let caps = collection.caps;
    caps.page == 0xff00 && (caps.usage == 0x01 || caps.input == 65) && (16..=65).contains(&caps.input)
}

/// Both receivers take four controllers and have one interface for each.
fn steam(device: &HidDevice) -> Vec<Reading> {
    let old = device.product == 0x1142;
    let first = if old { 1 } else { 2 };
    let slots = (first..first + 4).filter(|slot| device.has(|c| c.interface == Some(*slot) && is_steam_slot(c)));
    let readings = slots.map(|slot| {
        let reading = Reading::new(slot_id(device, slot), "Steam Controller", Kind::Gamepad);
        let port = device.open(Access::Listen, |c| c.interface == Some(slot) && is_steam_slot(c));
        match port.and_then(|mut port| steam_slot(&mut *port, if old { steam_2015 } else { steam_2026 })) {
            Some((level, power)) => Reading { level, power, ..reading },
            None => reading.unsure(), // most of the slots are free
        }
    });
    readings.collect()
}

enum Heard {
    Battery(State),
    /// Somebody is there.
    Alive,
    /// The controller has just gone.
    Gone,
    Other,
}

/// A controller that is on sends its state all the time, but its battery only every two seconds
/// and a half. So this takes longer than a reading should, but only when somebody is there.
fn steam_slot(port: &mut dyn Port, hear: fn(&[u8]) -> Heard) -> Option<State> {
    let start = Instant::now();
    let mut patience = Duration::from_millis(250);
    loop {
        let left = patience.checked_sub(start.elapsed())?;
        match hear(&port.read(left)?) {
            Heard::Battery(state) => return Some(state),
            Heard::Alive => patience = Duration::from_millis(3_000),
            Heard::Gone => return None,
            Heard::Other => {}
        }
    }
}

/// Steam Controller of 2026, on its puck (1304) or on the receiver inside the Steam Machine (1305).
fn steam_2026(report: &[u8]) -> Heard {
    match *report {
        [0x43, 1, level @ 0..=100, ..] => Heard::Battery((Some(level), Power::OnBattery)),
        [0x43, 2, level @ 0..=100, ..] => Heard::Battery((Some(level), Power::Charging)),
        [0x43, 4, level @ 0..=100, ..] => Heard::Battery((Some(level), Power::Full)),
        [0x79 | 0x46, 1, ..] => Heard::Gone,
        [0x79 | 0x46, 2, ..] | [0x42 | 0x45 | 0x47, ..] => Heard::Alive,
        _ => Heard::Other,
    }
}

/// Steam Controller of 2015, which uses AA batteries. The reports have no number.
fn steam_2015(report: &[u8]) -> Heard {
    match *report {
        [0, 1, 0, 4, 11, _, _, _, _, _, _, _, _, low, high, level @ 1..=100, ..] if low | high != 0 => {
            Heard::Battery((Some(level), Power::OnBattery))
        }
        [0, 1, 0, 3, _, 1, ..] => Heard::Gone,
        [0, 1, 0, 3, _, 2, ..] | [0, 1, 0, 1, ..] => Heard::Alive,
        _ => Heard::Other,
    }
}

// ---- 8BitDo

/// Ultimate 2 in Xbox mode: the receiver is asked for the data of its controller.
const ULTIMATE_2: Way = Way {
    channel: |c| is(c, 0xff7a, 0x01, 64, 64),
    read: |port, _| {
        question(port, &[0x81, 0x04, 0x21, 0x01, 0x00, 0x00, 0x06], &|r| match *r {
            // It does not say whether it is charging.
            [0x02, 0x04, 0x04, 0x00, 0x21, 0x01, 0x06, ..] => Some((Some(percent(*r.get(18)?)?), Power::OnBattery)),
            _ => None,
        })
    },
    ..ASK
};

/// The same one in DirectInput mode. Reports of old firmware are shorter and have no level.
const ULTIMATE_2_DIRECT_INPUT: Way = Way { channel: |c| is_gamepad(c) && c.input >= 34, ..PRO_3 };

const PRO_3: Way = Way {
    channel: is_gamepad_with_long_reports,
    read: |port, _| {
        listen(port, &mut |r| match *r {
            [0x01 | 0x04, ..] => r.get(14).and_then(|b| Some(charging_until_full(percent(b & 0x7f)?, b & 0x80 != 0))),
            _ => None,
        })
    },
    trust: Trust::Exact,
    ..LISTEN
};

/// Ultimate 3C+: the receiver passes the question on to the controller.
const ULTIMATE_3C: Way = Way {
    channel: |c| is(c, 0xffa0, 0x01, 64, 64),
    read: |port, _| {
        question(port, &[0x81, 0x85, 0xc0], &|r| match *r {
            [0x02, 0x04 | 0x05, _, _, 0xc0, _, length, _, low, high, ..] => {
                let data = r.get(18..18 + length as usize)?;
                let level = percent(*data.get(3)?)?;
                // It does not say whether it is charging.
                (modbus_sum(data) == [low, high]).then_some((Some(level), Power::OnBattery))
            }
            _ => None,
        })
    },
    ..ASK
};

/// CRC-16 of the Modbus protocol.
fn modbus_sum(data: &[u8]) -> [u8; 2] {
    let step = |sum: u16, _| if sum & 1 == 1 { sum >> 1 ^ 0xa001 } else { sum >> 1 };
    data.iter().fold(!0u16, |sum, byte| (0..8).fold(sum ^ *byte as u16, step)).to_le_bytes()
}

const RETRO_87_CABLE: Way = Way {
    channel: |c| is(c, 0xffa0, 0x01, 64, 64),
    read: |port, _| retro_87(port, 0x0a).map(|level| charging_until_full(level, true)),
    ..ASK
};

const RETRO_87_RECEIVER: Way = Way {
    // First, whether the keyboard is there.
    read: |port, _| {
        retro_87(port, 0x0b).filter(|linked| *linked == 1)?;
        retro_87(port, 0x0a).map(|level| (Some(level), Power::OnBattery))
    },
    ..RETRO_87_CABLE
};

/// Values from 1 to 100. "02 04 C0" is a no.
fn retro_87(port: &mut dyn Port, item: u8) -> Option<u8> {
    let answer = |r: &[u8]| match *r {
        [0x02, 0x04, 0xc0, ..] => Some(None),
        [0x02, 0x04, 0x03, which, ..] if which == item => Some(r.get(10).and_then(|v| percent(*v))),
        _ => None,
    };
    ask(port, &[0x81, 0x04, item], Duration::from_millis(400), answer).flatten()
}

// ---- GameSir

/// Nova family: "device info". While they charge some give no level (0xFF) and others set its top bit.
const NOVA: Way = Way {
    channel: |c| is(c, 0xff7a, 0x01, 65, 65),
    read: |port, _| {
        question(port, &[0x00, 0x01, 0x01], &|r| {
            // Bytes 3 to 7 are part of the address, and are zero when nobody is there.
            let [0, 0x01, _, address @ .., _] = r.get(..9)? else { return None };
            match *r.get(19)? {
                _ if address.iter().all(|b| *b == 0) => None,
                0xff => Some((None, Power::Charging)),
                value => Some(charging(percent(value & 0x7f)?, value & 0x80 != 0)),
            }
        })
    },
    ..ASK
};

/// Super Nova and Tarantula Pro: "device info" too, in other words.
const SUPER_NOVA: Way = Way {
    channel: |c| is(c, 0xffa0, c.usage, 64, 32) && c.feature == 0,
    read: |port, _| {
        question(port, &[0x07, 0x03, 0x0a, 0x01], &|r| match *r {
            [0x06, 14..=63, 0x0a, 0x01, ..] => match *r.get(13)? {
                0xff => Some((None, Power::Charging)),
                level => Some((Some(percent(level)?), Power::OnBattery)),
            },
            _ => None,
        })
    },
    ..ASK
};

/// Cyclone 2 and G7 Pro 8K: "read the current profile". After any question the controller sends its
/// state for a while, in this collection that games do not use. The first reports may be empty.
const GAMESIR_CONNECT: Way = Way {
    channel: |c| is(c, 0xfff0, 0x40, 64, 64),
    read: |port, _| {
        question(port, &[0x0f, 0x0b], &|r| {
            if r.first() != Some(&0x12) {
                return None;
            }
            let level = percent(*r.get(36)?)?;
            Some(if r[35] == 2 { (Some(level), Power::Full) } else { charging_until_full(level, r[35] & 1 == 1) })
        })
    },
    ..ASK
};

// ---- Flydigi

const VADER_5: Way = Way {
    channel: |c| (c.page, c.usage) == (0xffa0, 0x01) && (13..=65).contains(&c.input) && (6..=65).contains(&c.output),
    read: |port, _| flydigi(port, 0x00, &[130], 5),
    trust: Trust::Steps,
    ..ASK
};
const APEX_5: Way = Way { read: |port, _| flydigi(port, 0x03, &[128, 129, 133, 134, 135], 5), ..VADER_5 };
const APEX_6: Way = Way { read: |port, _| flydigi(port, 0x00, &[149, 150, 152], 10), ..VADER_5 };

/// "Device info", which SDL asks in the middle of a game too. Each model has some numbers of its
/// own and a level from 0 to `full`. The answer may have a report ID or not.
fn flydigi(port: &mut dyn Port, id: u8, models: &[u8], full: u8) -> Option<State> {
    question(port, &[id, 0x5a, 0xa5, 0x01, 0x02, 0x00], &|r| match *r {
        [_, 0x5a, 0xa5, 0x01, _, _, model, _, _, _, _, _, status, ..] if models.contains(&model) && status & 0x0f <= full => {
            let level = (status & 0x0f) * (100 / full);
            match status >> 4 {
                0 => Some((Some(level), Power::OnBattery)),
                1 => Some((Some(level), Power::Charging)),
                2 => Some((Some(100), Power::Full)),
                _ => None,
            }
        }
        _ => None,
    })
}

// ---- BEITONG

const BEITONG: Way = Way {
    channel: |c| is(c, 0x00ff, 0x03, 64, 64),
    read: |port, _| question(port, &[0x02, 0x15], &|r| beitong(r, |byte| byte)),
    ..ASK
};

/// This receiver tells the level every second without being asked.
const BEITONG_KP20D: Way = Way {
    access: Access::Listen,
    read: |port, _| wait_for(port, Duration::from_millis(1_200), &mut |r| beitong(r, |byte| byte)),
    ..BEITONG
};

/// The first KP20 changes the bytes with a fixed table.
const BEITONG_CIPHERED: Way =
    Way { read: |port, _| question(port, &[0x02, beitong_cipher(0x15)], &|r| beitong(r, beitong_decipher)), ..BEITONG };

fn beitong(report: &[u8], plain: fn(u8) -> u8) -> Option<State> {
    let [0x02, command, level, other, state, ..] = *report else { return None };
    // The question can come back, with zeros in the rest.
    if plain(command) != 0x15 || [level, other, state] == [0; 3] {
        return None;
    }
    Some(charging(percent(plain(level))?, plain(state) & 0x0f == 1))
}

const BEITONG_TABLE: [u8; 16] = [0x0, 0xa, 0x6, 0xf, 0x1, 0xc, 0x2, 0x9, 0xe, 0x3, 0x7, 0xd, 0x4, 0xb, 0x5, 0x8];

fn beitong_cipher(byte: u8) -> u8 {
    BEITONG_TABLE[(byte >> 4) as usize] << 4 | byte & 0x0f ^ 0x08
}

fn beitong_decipher(byte: u8) -> u8 {
    let high = BEITONG_TABLE.iter().position(|b| *b == byte >> 4).unwrap_or(0) as u8;
    high << 4 | byte & 0x0f ^ 0x08
}

// ---- others

const RAIKIRI: Way = Way {
    channel: |c| is(c, 0xff03, 0x01, 64, 64),
    read: |port, _| {
        let reply = |r: &[u8]| match *r {
            [0xb0, 0x12, 0x04, 0, 0, level, _, _, _, _, plugged @ 0..=1, ..] => Some(charging(percent(level)?, plugged == 1)),
            _ => None,
        };
        (0..2).find_map(|_| crate::hid::ask_within(port, &[0xb0, 0x12, 0x04], Duration::from_millis(450), reply))
    },
    ..ASK
};

/// LeadJoy and BIGBIG WON share a frame: A5, its length, the data and the sum of all that.
fn framed(report: &[u8]) -> Option<&[u8]> {
    let [0, frame @ ..] = report else { return None };
    let frame = frame.get(..*frame.get(1)? as usize)?;
    let (sum, data) = frame.split_last()?;
    (data.first() == Some(&0xa5) && data.iter().fold(0u8, |s, b| s.wrapping_add(*b)) == *sum).then_some(data)
}

/// The data is MessagePack: {"c": 14} is the question, and the answer is
/// {"c": 14, "e": error, "r": {"mb": level, "sb": 0, "cs": charging}}.
const LEADJOY: Way = Way {
    channel: |c| is(c, 0xff80, 0x01, 65, 65),
    read: |port, _| {
        question(port, &[0x00, 0xa5, 0x08, 0xcc, 0x81, 0xa1, b'c', 14, 0x0c], &|r| {
            let data = framed(r)?;
            // The value after a key. Small numbers take one byte.
            let value = |key: &[u8]| data.windows(key.len() + 1).find(|w| w.starts_with(key)).and_then(|w| w.last());
            if data.get(2) != Some(&0xcc) || value(b"\xa1c") != Some(&14) || value(b"\xa1e") != Some(&0) {
                return None;
            }
            Some(charging(percent(*value(b"\xa2mb")?)?, value(b"\xa2cs") == Some(&1)))
        })
    },
    ..ASK
};

// https://github.com/wushuai0802/myfinder-device-battery/pull/1881
// One HUB battery request, with the sequence echoed in the response.
const AXE: Way = Way {
    channel: |c| is(c, 0xff10, 1, 64, 64) && c.feature == 0,
    trust: Trust::Steps,
    read: |port, _| {
        let request = [0x80, 0xf9, 0x41, 0, 0x0b, 0x66, 0xbe, 0x40, 0x70, 0x9c, 0x35, 0x98, 0x73, 0x2e, 0xd8, 0x59];
        crate::hid::ask_within(port, &request, Duration::from_millis(800), |r| {
            if r.len() != 64 || !r.starts_with(&[0x81, 0xf9, 0x41, 0, 0x0f]) {
                return None;
            }
            // Each column in the HUB table represents one of four levels.
            let code = r[13] >> 4;
            let index = [2, 6, 0, 12, 5, 7, 1, 13].iter().position(|&n| n == code)?;
            Some(charging([0, 33, 67, 100][index % 4], index < 4))
        })
    },
    ..ASK
};

const BIGBIG_WON: Way = Way {
    channel: |c| is(c, 0xff7a, 0x01, 65, 65),
    read: |port, _| {
        question(port, &[0x00, 0xa5, 0x04, 0x04, 0xad], &|r| match *framed(r)? {
            [_, _, 0x04, level, plugged, ..] => Some(charging_until_full(percent(level)?, plugged == 1)),
            _ => None,
        })
    },
    ..ASK
};

/// BIGBIG WON is now called MOJHON, and the collection has moved.
const MOJHON: Way = Way { channel: |c| is(c, 0xffab, 0x01, 65, 65), ..BIGBIG_WON };

// ---- Xbox

/// What XInput says about one of its four controllers.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub vendor: u16,
    pub product: u16,
    /// Kind of battery and level, with the numbers of XInput.
    pub battery: u8,
    pub level: u8,
}

const MICROSOFT: u16 = 0x045e;

/// Names, with all the numbers of each controller. The first number is its identity, also when it
/// is connected in another way.
const XBOX: &[(&str, &[u16])] = &[
    ("Xbox Series X|S Controller", &[0x0b12]),
    ("Xbox One S Controller", &[0x02ea, 0x02e0, 0x02fd]),
    ("Xbox One Controller", &[0x02d1, 0x02dd]),
    ("Xbox Elite Controller Series 2", &[0x0b00, 0x0b05]),
    ("Xbox Elite Controller", &[0x02e3]),
    ("Xbox Adaptive Controller", &[0x0b0a, 0x0b0c]),
    ("Xbox 360 Controller", &[0x02a1, 0x028e, 0x0291, 0x02a9, 0x0719]),
];
/// Bluetooth LE: Windows has the exact level.
const XBOX_LOW_ENERGY: [u16; 4] = [0x0b13, 0x0b20, 0x0b21, 0x0b22];
/// Classic bluetooth: Windows has no level.
const XBOX_BLUETOOTH: [u16; 4] = [0x02e0, 0x02fd, 0x0b05, 0x0b0c];

/// Readings for the Xbox controllers that XInput sees. `known` are the ones that Windows already
/// has over bluetooth, which are exact.
///
/// XInput has four steps. Windows gives 10, 40, 70 and 100 % for them in its newer
/// Windows.Gaming.Input (battery-hub #668). A cable and the receivers of other brands are both
/// "wired", without level, and the type of battery is unknown for a minute after the controller is
/// turned on.
pub fn xbox(slots: &[Slot], known: &[Reading]) -> Vec<Reading> {
    let bluetooth_known = known.iter().any(|r| r.level.is_some() && r.name.to_lowercase().contains("xbox"));
    let readings = slots.iter().filter_map(|slot| {
        const ALKALINE: u8 = 2;
        const NICKEL: u8 = 3;
        let level = *[10, 40, 70, 100].get(slot.level as usize)?;
        let microsoft = slot.vendor == MICROSOFT;
        let bluetooth = microsoft && XBOX_BLUETOOTH.contains(&slot.product);
        let elsewhere = microsoft && XBOX_LOW_ENERGY.contains(&slot.product)
            || bluetooth && bluetooth_known
            || PADS.iter().any(|p| {
                (p.vendor, p.product) == (slot.vendor, slot.product)
                    && ((p.vendor, p.product) != (0x413d, 0x2131)
                        || known.iter().any(|r| r.id == "413d:2131" && r.level.is_some()))
            });
        // Other brands leave the lowest step there when they do not know it (HaloBattery #143,
        // battery-hub #581).
        let made_up = slot.level == 0 && (!microsoft || bluetooth);
        if !matches!(slot.battery, ALKALINE | NICKEL) || elsewhere || made_up {
            return None;
        }
        let model = XBOX.iter().find(|(_, products)| microsoft && products.contains(&slot.product));
        let (name, id) = match model {
            Some((name, products)) => (*name, id_of(MICROSOFT, products[0])),
            None if slot.product == 0 => ("Xbox Controller", "xbox".to_string()),
            None => ("Xbox Controller", id_of(slot.vendor, slot.product)),
        };
        Some(Reading::new(id, name, Kind::Gamepad).level(level).trust(Trust::Steps))
    });
    readings.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::fake::{self, Step, Step::*};

    fn caps(page: u16, usage: u16, input: u16, output: u16) -> Caps {
        Caps { page, usage, input, output, feature: 0 }
    }

    /// Report with some bytes in it and zeros in the rest.
    fn report(length: usize, bytes: &[(usize, &[u8])]) -> Vec<u8> {
        let mut data = vec![0; length];
        bytes.iter().for_each(|(at, bytes)| data[*at..at + bytes.len()].copy_from_slice(bytes));
        data
    }

    fn hex(text: &str) -> Vec<u8> {
        text.as_bytes().chunks(2).map(|b| u8::from_str_radix(str::from_utf8(b).unwrap(), 16).unwrap()).collect()
    }

    fn only(device: &HidDevice) -> (Option<u8>, Power) {
        assert!((DRIVER.supports)(device));
        let readings = read(device);
        assert_eq!(readings.len(), 1);
        (readings[0].level, readings[0].power)
    }

    /// Asks a device whose only collection is `caps` and follows `steps`.
    fn answer(vendor: u16, product: u16, caps: Caps, steps: &[Step]) -> (Option<u8>, Power) {
        let device = fake::device(vendor, product, caps, steps);
        let state = only(&device);
        assert_eq!(device.fake.unwrap().left(), 0);
        state
    }

    const PLAYSTATION: Caps = Caps { page: 1, usage: 5, input: 64, output: 48, feature: 64 };

    fn sony_device(product: u16, reports: &[Vec<u8>]) -> HidDevice {
        fake::device(0x054c, product, PLAYSTATION, &reports.iter().cloned().map(Input).collect::<Vec<_>>())
    }

    #[test]
    fn dualsense_on_its_cable() {
        for (status, expected) in [
            (0x29, (Some(100), Power::Full)), // seen in a full one (Joule)
            (0x16, (Some(65), Power::Charging)),
            (0x07, (Some(75), Power::OnBattery)),
            (0x0a, (Some(100), Power::OnBattery)),
            (0xf3, (None, Power::OnBattery)), // fault
        ] {
            let device = sony_device(0x0ce6, &[report(64, &[(0, &[1]), (53, &[status])])]);
            assert_eq!(only(&device), expected, "{status:02x}");
            assert!(read(&device)[0].wired);
        }
    }

    fn over_bluetooth(product: u16, input: u16, reports: &[&[u8]]) -> HidDevice {
        let steps: Vec<Step> = reports.iter().map(|r| Input(r.to_vec())).collect();
        let mut device = fake::device(0x054c, product, Caps { input, ..PLAYSTATION }, &steps);
        device.bus = Bus::Bluetooth;
        device
    }

    #[test]
    fn dualsense_over_bluetooth_only_with_the_long_report() {
        // Real reports, at 95 % (Joule) and at 15 % (VigilWatt).
        let joule = hex("31617f7e7f7b0000010800000055c2641b0600040000005e02151f3effc4d5a64b0e84c0422185df961b840909000000\
                         00008de1a64b0900007981c90ee05259a3000000000000000000d615943e");
        let vigil_watt = hex("31d18082818500000108000000771ebcd200000e00ffffbaffff1e54053b3a93250e8161862e80000000810909\
                              0000000000e3429325010000b4dd79d1fd2d37c2000000000000000000b1094c4e");
        let short = report(78, &[(0, &[0x01, 0x80, 0x80, 0x80, 0x80, 0x08])]);
        let mut broken = joule.clone();
        broken[54] = 0x02;
        let device = over_bluetooth(0x0ce6, 78, &[&short, &broken, &joule]);
        assert_eq!(only(&device), (Some(95), Power::OnBattery));
        assert_eq!(only(&over_bluetooth(0x0ce6, 78, &[&vigil_watt])), (Some(15), Power::OnBattery));
        // Nobody has turned the long reports on. It must not be asked for them.
        let device = over_bluetooth(0x0ce6, 78, &[&short, &short]);
        assert!((DRIVER.supports)(&device) && read(&device).is_empty());
    }

    #[test]
    fn dualshock_over_bluetooth_only_with_the_long_report() {
        // Start of a real one (Joule #143). Its end was not published, so the sum comes from zlib.
        let start = hex("11c0007f7c7f810800600000af5412ebfccf00c103bf0337160cf1000000000008");
        let real = report(78, &[(0, &start), (74, &[0xdf, 0xf6, 0x4c, 0xcc])]);
        let reading = read(&over_bluetooth(0x09cc, 547, &[&real])).remove(0);
        assert_eq!((reading.level, reading.power, reading.wired), (Some(85), Power::OnBattery, false));
        // Sound without the state of the controller.
        let mut sound = report(78, &[(0, &start), (74, &[0x15, 0x5f, 0x49, 0x9b])]);
        sound[1] = 0x40;
        assert!(read(&over_bluetooth(0x09cc, 547, &[&sound])).is_empty());
    }

    #[test]
    fn dualshock_on_usb() {
        let on_usb = |product, status: [u8; 2]| only(&sony_device(product, &[report(64, &[(0, &[1]), (30, &status)])]));
        assert_eq!(on_usb(0x09cc, [0x18, 0]), (Some(85), Power::Charging)); // seen in a real one (Joule #142)
        assert_eq!(on_usb(0x05c4, [0x1a, 0]), (Some(100), Power::Charging));
        assert_eq!(on_usb(0x05c4, [0x1b, 0]), (Some(100), Power::Full));
        assert_eq!(on_usb(0x09cc, [0x1f, 0]), (None, Power::OnBattery)); // cannot charge
        assert_eq!(on_usb(0x09cc, [0x05, 0]), (None, Power::OnBattery)); // it only poses as one
        // Sony's wireless adapter: the controller is on battery, and then it is off.
        assert_eq!(on_usb(0x0ba0, [0x05, 0]), (Some(55), Power::OnBattery));
        assert_eq!(on_usb(0x0ba0, [0x00, 0x04]), (None, Power::OnBattery));
        assert_eq!(read(&sony_device(0x0ba0, &[]))[0].id, "054c:09cc");
    }

    #[test]
    fn a_virtual_controller_is_not_a_controller() {
        let mut device = sony_device(0x05c4, &[]);
        device.label = "Virtual DualShock 4 Controller".into();
        assert!(!(DRIVER.supports)(&device));
        device.label = "Wireless Controller".into();
        assert!((DRIVER.supports)(&device));
        device.bus = Bus::Virtual;
        assert!(!(DRIVER.supports)(&device));
    }

    #[test]
    fn the_receiver_of_a_ps5_controller_repeats_itself_when_it_is_off() {
        let at = |counter: u8, status: u8| Input(report(64, &[(0, &[1]), (12, &[counter]), (30, &[status])]));
        let receiver = |steps: &[Step]| only(&fake::device(0x1532, 0x100c, PLAYSTATION, steps));
        assert_eq!(receiver(&[at(7, 0x06), at(7, 0x06), at(8, 0x06)]), (Some(65), Power::OnBattery));
        assert_eq!(receiver(&[at(7, 0x06), at(7, 0x06), Silence]), (None, Power::OnBattery));
        assert_eq!(receiver(&[at(7, 0x0c), at(8, 0x0c), Silence]), (None, Power::OnBattery)); // it does not say
        let cable = fake::device(0x1532, 0x100b, PLAYSTATION, &[at(0, 0x14)]);
        assert_eq!(only(&cable), (Some(45), Power::Charging));
        assert_eq!((read(&cable)[0].id.as_str(), read(&cable)[0].wired), ("1532:100c", true));
    }

    #[test]
    fn switch_controllers_have_five_levels() {
        let pro = |reports: &[&[u8]]| {
            let steps: Vec<Step> = reports.iter().map(|r| Input(r.to_vec())).collect();
            let mut device = fake::device(0x057e, 0x2009, caps(1, 5, 362, 49), &steps);
            device.bus = Bus::Bluetooth;
            read(&device).first().map(|r| (r.level, r.power, r.trust))
        };
        assert_eq!(pro(&[&[0x30, 0x55, 0x60]]), Some((Some(75), Power::OnBattery, Trust::Steps)));
        assert_eq!(pro(&[&[0x30, 0x55, 0x51]]), Some((Some(50), Power::Charging, Trust::Steps)));
        assert_eq!(pro(&[&[0x30, 0x55, 0x91]]), Some((Some(100), Power::Full, Trust::Exact)));
        // The short report has buttons in that place, and 5 is not a level.
        assert_eq!(pro(&[&[0x3f, 0x00, 0x80], &[0x30, 0x55, 0xa0]]), None);
    }

    fn steam_device(product: u16, first: u8, input: u16, steps: &[Step]) -> HidDevice {
        let mut device = fake::device_with(0x28de, product, &[caps(0xff00, 1, input, 64); 4], steps);
        device.collections.iter_mut().zip(first..).for_each(|(c, interface)| c.interface = Some(interface));
        device
    }

    #[test]
    fn steam_controller_on_its_puck() {
        // Captured by an Octans user (#245). The other slots are empty.
        let state = Input(vec![0x42, 0x4c, 0, 0, 0, 1]);
        let other = Input(vec![0x7b, 0xf7, 0x01, 0x83]);
        let battery = Input(vec![0x43, 0x01, 0x5f, 0x12, 0x10, 0x64, 0x0f, 0, 0, 0, 0, 0, 0, 0x9f, 0x7e]);
        let device = steam_device(0x1304, 2, 54, &[Silence, state.clone(), other, state.clone(), battery, Silence, Silence]);
        assert!((DRIVER.supports)(&device));
        let readings = read(&device);
        assert_eq!(readings.iter().map(|r| r.level).collect::<Vec<_>>(), [None, Some(95), None, None]);
        assert_eq!(readings.iter().map(|r| r.certain).collect::<Vec<_>>(), [false, true, false, false]);
        assert_eq!(readings[1].id, "28de:1304:3");
        let full = Input(vec![0x43, 4, 0x64]);
        let gone = Input(vec![0x79, 1]);
        let readings = read(&steam_device(0x1305, 2, 54, &[state, gone, full]));
        assert_eq!((readings[0].level, readings[1].level, readings[1].power), (None, Some(100), Power::Full));
    }

    #[test]
    fn steam_controller_of_2015() {
        let state = Input(vec![0, 1, 0, 1, 60]);
        let battery = Input(report(65, &[(1, &[1, 0, 4, 11]), (13, &[0x22, 0x0b, 74])]));
        let empty = Input(report(65, &[(1, &[1, 0, 4, 11])]));
        let mut device = steam_device(0x1142, 1, 65, &[state, empty, battery]);
        device.collections[0].caps.usage = 2;
        assert!((DRIVER.supports)(&device));
        let readings = read(&device);
        assert_eq!((readings[0].level, readings[0].id.as_str()), (Some(74), "28de:1142:1"));
    }

    #[test]
    fn eight_bit_do_ultimate_2() {
        let vendor = caps(0xff7a, 1, 64, 64);
        let request = Write(vec![0x81, 0x04, 0x21, 0x01, 0x00, 0x00, 0x06]);
        let link = Input(report(64, &[(0, &[0x02, 0x04, 0x04, 0x00, 0x20, 0x01, 0x01]), (18, &[1])]));
        let reply = |level| Input(report(64, &[(0, &[0x02, 0x04, 0x04, 0x00, 0x21, 0x01, 0x06]), (18, &[level])]));
        // An answer for the program of the brand, and then ours.
        assert_eq!(answer(0x2dc8, 0x310b, vendor, &[request.clone(), link, reply(64)]), (Some(64), Power::OnBattery));
        let off = [request.clone(), reply(0), Silence, request, Silence];
        assert_eq!(answer(0x2dc8, 0x310b, vendor, &off), (None, Power::OnBattery));
        // The receiver without controller: not a word to it, and not shown before it gives a level.
        let idle = fake::device(0x2dc8, 0x6013, caps(0xffa0, 1, 64, 64), &[]);
        assert_eq!(only(&idle).0, None);
        assert_eq!((read(&idle)[0].id.as_str(), read(&idle)[0].certain), ("2dc8:310b", false));
    }

    #[test]
    fn eight_bit_do_in_direct_input_mode() {
        let at = |id, value| Input(report(34, &[(0, &[id]), (14, &[value])]));
        let gamepad = caps(1, 5, 34, 0);
        assert_eq!(answer(0x2dc8, 0x6012, gamepad, &[at(1, 0), at(3, 50), at(1, 0x80 | 55)]), (Some(55), Power::Charging));
        assert_eq!(answer(0x2dc8, 0x6009, gamepad, &[at(4, 76)]), (Some(76), Power::OnBattery));
        // Reports without level (old firmware), and the collection of XInput.
        for (product, input) in [(0x6012, 12), (0x6012, 15), (0x6009, 15), (0x6009, 16)] {
            assert!(!(DRIVER.supports)(&fake::device(0x2dc8, product, caps(1, 5, input, 0), &[])));
        }
    }

    #[test]
    fn eight_bit_do_ultimate_3c() {
        let request = Write(vec![0x81, 0x85, 0xc0]);
        // Start of a real answer at 98 % (BatteryHub #911). Its end was not published, so the sum
        // is ours.
        let head: &[u8] = &[0x02, 0x05, 0, 0, 0xc0, 0, 0x2e, 0, 0xd2, 0x3b, 0x2e, 0, 0, 0, 0, 0, 0, 0, 0x66, 0x20, 0, 0x62, 0x64];
        let vendor = caps(0xffa0, 1, 64, 64);
        let good = report(64, &[(0, head)]);
        assert_eq!(answer(0x2dc8, 0x2069, vendor, &[request.clone(), Input(good.clone())]), (Some(98), Power::OnBattery));
        let mut broken = good;
        broken[21] = 12;
        let steps = [request.clone(), Input(broken), Silence, request, Silence];
        assert_eq!(answer(0x2dc8, 0x2069, vendor, &steps), (None, Power::OnBattery));
    }

    #[test]
    fn eight_bit_do_retro_87_keyboard() {
        let all = [caps(1, 6, 9, 2), caps(0xffa0, 1, 64, 64)];
        let (link, level) = (Write(vec![0x81, 0x04, 0x0b]), Write(vec![0x81, 0x04, 0x0a]));
        let linked = |yes| Input(vec![0x02, 0x04, 0x03, 0x0b, 0x01, 0, 0, 0, 0, 0, yes]);
        let by_itself = Input(vec![0x02, 0x04, 0x03, 0x09, 0x10]);
        let info = Input(vec![0x02, 0x04, 0x03, 0x0a, 0x06, 0, 0, 0, 0, 0, 96, 0x6b, 0, 0, 0, 0x02]);
        let on = fake::device_with(0x2dc8, 0x202e, &all, &[link.clone(), linked(1), level.clone(), by_itself, info.clone()]);
        let reading = read(&on).remove(0);
        assert_eq!((reading.level, reading.power, reading.kind), (Some(96), Power::OnBattery, Kind::Keyboard));
        let off = fake::device_with(0x2dc8, 0x202e, &all, &[link.clone(), linked(0)]);
        assert_eq!(only(&off).0, None);
        let refused = fake::device_with(0x2dc8, 0x202e, &all, &[link, Input(vec![0x02, 0x04, 0xc0])]);
        assert_eq!(only(&refused).0, None);
        let cable = fake::device_with(0x2dc8, 0x2028, &all, &[level, info]);
        assert_eq!(only(&cable), (Some(96), Power::Charging));
        // The controller with the same number.
        assert!(!(DRIVER.supports)(&fake::device_with(0x2dc8, 0x202e, &[caps(1, 5, 34, 0), all[1]], &[])));
    }

    #[test]
    fn gamesir_nova() {
        let vendor = caps(0xff7a, 1, 65, 65);
        let request = Write(vec![0x00, 0x01, 0x01]);
        // Real answer at 22 % (BatteryHub #826), after a frame that the receiver sends by itself.
        let head: &[u8] = &[0x00, 0x01, 0xc1, 0x77, 0xab, 0x55, 0x03, 0x01, 0, 0, 0, 0x28];
        let reply = |level| Input(report(65, &[(0, head), (17, &[0x04, 0x02, level])]));
        let by_itself = Input(vec![0x00, 0xf4, 0x00, 0x01]);
        assert_eq!(answer(0x3537, 0x1098, vendor, &[request.clone(), by_itself, reply(0x16)]), (Some(22), Power::OnBattery));
        assert_eq!(answer(0x3537, 0x100f, vendor, &[request.clone(), reply(0xff)]), (None, Power::Charging));
        assert_eq!(answer(0x3537, 0x1141, vendor, &[request.clone(), reply(0x80 | 55)]), (Some(55), Power::Charging));
        // Our own question back, and a receiver without controller.
        let nobody = Input(report(65, &[(1, &[0x01, 0x77]), (19, &[50])]));
        let steps = [request.clone(), Input(vec![0x00, 0x01, 0x01]), nobody, Silence, request, Silence];
        assert_eq!(answer(0x3537, 0x1098, vendor, &steps), (None, Power::OnBattery));
    }

    #[test]
    fn gamesir_super_nova() {
        let vendor = caps(0xffa0, 1, 64, 32);
        let request = Write(vec![0x07, 0x03, 0x0a, 0x01]);
        // 96 % in the controller of a BatteryHub user.
        let reply = |level| Input(report(64, &[(0, &[0x06, 0x0e, 0x0a, 0x01, 0x01, 0x12, 0x34, 1, 2, 3, 4, 5, 6, level, 0x02])]));
        assert_eq!(answer(0x3537, 0x103e, vendor, &[request.clone(), reply(0x60)]), (Some(96), Power::OnBattery));
        assert_eq!(answer(0x3537, 0x100e, vendor, &[request.clone(), reply(0xff)]), (None, Power::Charging));
        let state = Input(vec![0x06, 0x0e, 0x0b, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 50, 2]);
        assert_eq!(answer(0x3537, 0x103e, vendor, &[request.clone(), state, Silence, request.clone(), Silence]).0, None);
        let mut device = fake::device(0x3537, 0x103e, vendor, &[request.clone(), reply(50)]);
        device.label = "GameSir-Super Nova".into();
        assert_eq!(read(&device)[0].name, "GameSir-Super Nova");
    }

    #[test]
    fn gamesir_connect() {
        let vendor = caps(0xfff0, 0x40, 64, 64);
        let request = Write(vec![0x0f, 0x0b]);
        // Real report of a G7 Pro 8K at 77 % (BatteryHub).
        let mut real = report(64, &[(0, &[0x12, 0x80, 0x80, 0x80, 0x80, 0x0f]), (10, &[0x6f, 0x4a]), (36, &[0x4d, 0x01, 0xff])]);
        let empty = Input(report(64, &[(0, &[0x12])]));
        let event = Input(report(64, &[(0, &[0x10]), (36, &[50])]));
        let steps = [request.clone(), event, empty.clone(), Input(real.clone())];
        assert_eq!(answer(0x3537, 0x10c6, vendor, &steps), (Some(77), Power::OnBattery));
        real[35] = 1;
        assert_eq!(answer(0x3537, 0x10c5, vendor, &[request.clone(), Input(real.clone())]), (Some(77), Power::Charging));
        (real[35], real[36]) = (2, 100);
        assert_eq!(answer(0x3537, 0x100b, vendor, &[request.clone(), Input(real)]), (Some(100), Power::Full));
        // A receiver without controller only sends empty reports.
        assert_eq!(answer(0x3537, 0x10c6, vendor, &[request.clone(), empty, Silence, request, Silence]).0, None);
        let mut shared = fake::device(0x3537, 0x0575, vendor, &[]);
        assert!(!(DRIVER.supports)(&shared));
        shared.label = "GameSir-Cyclone 2".into();
        assert!((DRIVER.supports)(&shared));
    }

    #[test]
    fn flydigi_says_its_level_in_steps() {
        // Real answer of an Apex 5 with its battery full (openflydigi).
        let apex = Input(vec![4, 0x5a, 0xa5, 1, 1, 0, 0x80, 2, 0, 0, 0, 0, 0x05, 0x45, 1, 0, 0x70, 0x45, 0x21, 0x31, 0x45, 0x25]);
        let steps = [Write(vec![0x03, 0x5a, 0xa5, 0x01, 0x02, 0x00]), Input(vec![4, 0x5a, 0xa5, 0xef]), apex];
        assert_eq!(answer(0x37d7, 0x2501, caps(0xffa0, 1, 32, 32), &steps), (Some(100), Power::OnBattery));
        let vader = |status| {
            let steps =
                [Write(vec![0x00, 0x5a, 0xa5, 0x01, 0x02]), Input(vec![0, 0x5a, 0xa5, 1, 1, 0, 130, 1, 0, 0, 0, 0, status])];
            answer(0x37d7, 0x2401, caps(0xffa0, 1, 33, 33), &steps)
        };
        assert_eq!(vader(0x15), (Some(100), Power::Charging)); // seen on its cable (HaloBattery #191)
        assert_eq!(vader(0x14), (Some(80), Power::Charging));
        assert_eq!(vader(0x02), (Some(40), Power::OnBattery));
        assert_eq!(vader(0x25), (Some(100), Power::Full));
        let steps = [Write(vec![0x00, 0x5a, 0xa5, 0x01]), Input(vec![0, 0x5a, 0xa5, 1, 0, 0, 149, 1, 0, 0, 0, 0, 0x07])];
        assert_eq!(answer(0x37d7, 0x2502, caps(0xffa0, 1, 33, 33), &steps), (Some(70), Power::OnBattery));
        // Another model number, and a step that does not exist.
        let request = Write(vec![0x00, 0x5a, 0xa5, 0x01]);
        let wrong = [(131, 0x03), (130, 0x06), (130, 0x33)]
            .map(|(model, status)| Input(vec![0, 0x5a, 0xa5, 1, 0, 0, model, 1, 0, 0, 0, 0, status]));
        let mut steps = vec![request.clone()];
        steps.extend(wrong);
        steps.extend([Silence, request, Silence]);
        assert_eq!(answer(0x37d7, 0x2401, caps(0xffa0, 1, 33, 33), &steps).0, None);
    }

    #[test]
    fn beitong_in_plain_and_in_cipher() {
        let vendor = caps(0x00ff, 0x03, 64, 64);
        let request = Write(vec![0x02, 0x15]);
        // Real answers of a KP40D (HaloBattery) and of a KP20D, on its cable and by itself
        // (VigilWatt).
        let kp40d = Input(vec![0x02, 0x15, 0x58, 0x00, 0x50, 0x01, 0x00, 0xf0, 0x0f, 0x01]);
        let key = Input(vec![0x02, 0x25, 0x40, 0x00, 0x50]);
        assert_eq!(answer(0x20bc, 0x515c, vendor, &[request.clone(), key, kp40d]), (Some(88), Power::OnBattery));
        let cable = Input(vec![0x02, 0x15, 0x4e, 0x00, 0x51, 0x05]);
        assert_eq!(answer(0x20bc, 0x5158, vendor, &[request.clone(), cable]), (Some(78), Power::Charging));
        assert_eq!(answer(0x20bc, 0x5159, vendor, &[Input(vec![0x02, 0x15, 0x27, 0x00, 0x50])]), (Some(39), Power::OnBattery));
        // The question back is not an answer.
        let steps = [request.clone(), Input(vec![0x02, 0x15]), Silence, request, Silence];
        assert_eq!(answer(0x20bc, 0x5130, vendor, &steps).0, None);

        assert!((0..=255).all(|b| beitong_decipher(beitong_cipher(b)) == b));
        let request = Write(vec![0x02, 0xad]);
        let reply = Input([0x15, 80, 0, 1].into_iter().fold(vec![0x02], |r, b| [r, vec![beitong_cipher(b)]].concat()));
        assert_eq!(answer(0x20bc, 0x5128, vendor, &[request.clone(), reply]), (Some(80), Power::Charging));
        // 8 % is a zero in cipher, and must not pass for the question.
        let low = Input(vec![0x02, 0xad, 0x00, 0x08, 0x08]);
        assert_eq!(answer(0x20bc, 0x5128, vendor, &[request.clone(), low]), (Some(8), Power::OnBattery));
        let steps = [request.clone(), Input(vec![0x02, 0xad]), Silence, request, Silence];
        assert_eq!(answer(0x20bc, 0x5128, vendor, &steps).0, None);
    }

    #[test]
    fn raikiri_2_cable_uses_only_the_vendor_interface() {
        let steps = [
            Write(fake::hex("b0 12 04")),
            Input(fake::hex("b0 12 03 00 00 05")),
            Input(fake::hex("b0 12 04 00 00 61 02 14 45 10 01")),
        ];
        let channels = [0xff13, 0xffc3, 0xff03].map(|page| caps(page, 1, 64, 64));
        let mut d = fake::device_with(0x0b05, 0x1c91, &channels, &steps);
        assert!(find(&d).is_none());
        for c in &mut d.collections {
            c.interface = Some(4);
        }
        let Some(pad) = find(&d) else { panic!("missing cable") };
        assert_eq!(d.collections.iter().filter(|c| pad.uses(c)).count(), 1);
        let r = read(&d).remove(0);
        assert_eq!((r.id.as_str(), r.level, r.power, r.wired), ("0b05:1c92", Some(97), Power::Charging, true));
        assert!(xbox(&[slot(0x0b05, 0x1c91, 3, 2)], &[]).is_empty());
    }

    #[test]
    fn raikiri_2() {
        let reply = Input(vec![0xb0, 0x12, 0x04, 0, 0, 69, 0, 0, 0, 0, 1]);
        let steps = [Write(vec![0xb0, 0x12, 0x04]), Input(vec![0xb0, 0x12, 0x05, 0, 0, 12]), reply];
        assert_eq!(answer(0x0b05, 0x1c92, caps(0xff03, 1, 64, 64), &steps), (Some(69), Power::Charging));
    }

    #[test]
    fn leadjoy() {
        let vendor = caps(0xff80, 1, 65, 65);
        let request = Write(vec![0x00, 0xa5, 0x08, 0xcc, 0x81, 0xa1, 0x63, 0x0e, 0x0c]);
        // Real answer of a Saber Plus at 77 % (Voltide).
        let mut real = vec![0x00, 0xa5, 0x1a, 0xcc, 0x83, 0xa1, 0x63, 0x0e, 0xa1, 0x65, 0x00, 0xa1, 0x72, 0x83];
        real.extend([0xa2, 0x6d, 0x62, 0x4d, 0xa2, 0x73, 0x62, 0x00, 0xa2, 0x63, 0x73, 0x00, 0x69]);
        assert_eq!(answer(0x4131, 0x3519, vendor, &[request.clone(), Input(real.clone())]), (Some(77), Power::OnBattery));
        (real[25], real[26]) = (1, 0x6a);
        assert_eq!(answer(0x4131, 0x3519, vendor, &[request.clone(), Input(real.clone())]), (Some(77), Power::Charging));
        real[17] = 12; // the sum is wrong
        let echo = Input(vec![0x00, 0xa5, 0x08, 0xcc, 0x81, 0xa1, 0x63, 0x0e, 0x0c]);
        let steps = [request.clone(), echo, Input(real), Silence, request, Silence];
        assert_eq!(answer(0x4131, 0x3519, vendor, &steps).0, None);
    }

    #[test]
    fn battle_axe_checks_the_shared_receiver_and_the_power_code() {
        let channel = caps(0xff10, 1, 64, 64);
        let query = Write(hex("80f941000b66be40709c3598732ed859"));
        let answer = report(64, &[(0, &hex("81f941000fc503af98379a30d41718a25ff71039"))]);
        let mut wrong = answer.clone();
        wrong[2] = 0x42;
        let mut invalid = answer.clone();
        invalid[13] = 0xf0;
        let steps = [query.clone(), Input(wrong), Input(invalid), Input(answer.clone())];
        let mut d = fake::device(0x413d, 0x2131, channel, &steps);
        d.collections[0].interface = Some(1);
        assert!(!(DRIVER.supports)(&d));
        d.label = "ATK AXE".into();
        assert!((DRIVER.supports)(&d));
        let radio = read(&d).remove(0);
        assert_eq!((radio.level, radio.power, radio.trust, radio.certain), (Some(67), Power::OnBattery, Trust::Steps, false));
        let mut charging = answer;
        charging[13] = 0x60;
        let cable = fake::device(0x373b, 0x10fc, channel, &[query, Input(charging)]);
        let wired = read(&cable).remove(0);
        assert_eq!((wired.id, wired.wired, wired.level, wired.power), (radio.id, true, Some(33), Power::Charging));
    }

    #[test]
    fn bigbig_won() {
        let request = Write(vec![0x00, 0xa5, 0x04, 0x04, 0xad]);
        // Real answer of a ZJ-BLACK_F at 79 % (BatteryHub), and one of a Gale 2 (battray).
        let black = Input(vec![0x00, 0xa5, 0x06, 0x04, 0x4f, 0x00, 0xfe]);
        let echo = Input(vec![0x00, 0xa5, 0x04, 0x04, 0xad]);
        let steps = [request.clone(), echo, black];
        assert_eq!(answer(0x413d, 0x2104, caps(0xff7a, 1, 65, 65), &steps), (Some(79), Power::OnBattery));
        let gale = Input(vec![0x00, 0xa5, 0x06, 0x04, 0x24, 0x01, 0xd4]);
        assert_eq!(answer(0xe2b7, 0x122c, caps(0xffab, 1, 65, 65), &[request.clone(), gale]), (Some(36), Power::Charging));
        let broken =
            [vec![0x00, 0xa5, 0x06, 0x04, 0x24, 0x01, 0xd5], vec![0x00, 0xa5], vec![0x00, 0xa5, 0x00], vec![0x00, 0xa5, 0xff]];
        let mut steps = vec![request.clone()];
        steps.extend(broken.map(Input));
        steps.extend([Silence, request, Silence]);
        assert_eq!(answer(0xe2b7, 0x122c, caps(0xffab, 1, 65, 65), &steps).0, None);
    }

    fn slot(vendor: u16, product: u16, battery: u8, level: u8) -> Slot {
        Slot { vendor, product, battery, level }
    }

    #[test]
    fn xbox_controllers_have_four_steps() {
        let readings = xbox(&[slot(MICROSOFT, 0x0b12, 2, 2), slot(MICROSOFT, 0x02ea, 3, 0), slot(0, 0, 2, 3)], &[]);
        let expected = [("Xbox Series X|S Controller", 70), ("Xbox One S Controller", 10), ("Xbox Controller", 100)];
        assert_eq!(readings.iter().map(|r| (r.name.as_str(), r.level.unwrap())).collect::<Vec<_>>(), expected);
        assert!(readings.iter().all(|r| r.trust == Trust::Steps));
        // Off, on a cable, or a type that does not say anything. And a level that does not exist.
        assert!(xbox(&[0, 1, 0xff].map(|battery| slot(MICROSOFT, 0x0b12, battery, 3)), &[]).is_empty());
        assert!(xbox(&[slot(MICROSOFT, 0x0b12, 2, 4)], &[]).is_empty());
    }

    #[test]
    fn xbox_controllers_that_are_better_known_elsewhere() {
        let known = [Reading::new("bt:1".into(), "Xbox Wireless Controller", Kind::Gamepad).level(71)];
        // Bluetooth LE always, and classic bluetooth when Windows has a level.
        assert!(xbox(&[slot(MICROSOFT, 0x0b13, 3, 2)], &[]).is_empty());
        assert!(xbox(&[slot(MICROSOFT, 0x02e0, 3, 2)], &known).is_empty());
        assert_eq!(xbox(&[slot(MICROSOFT, 0x02e0, 3, 2)], &[])[0].id, "045e:02ea");
        // Another one, on the wireless adapter, at the same time.
        assert_eq!(xbox(&[slot(MICROSOFT, 0x0b12, 2, 1)], &known).len(), 1);
        // Read through its own collection.
        assert!(xbox(&[slot(0x3537, 0x1098, 3, 2)], &[]).is_empty());
        // The lowest step of other brands and over bluetooth is made up.
        assert!(xbox(&[slot(0x3537, 0x109c, 3, 0), slot(MICROSOFT, 0x02e0, 3, 0)], &[]).is_empty());
        assert_eq!(xbox(&[slot(0x3537, 0x109c, 3, 2)], &[])[0].level, Some(70));
    }

    /// A port that gives the same report again and again, as short as it is.
    struct Broken(Vec<u8>, u8);

    impl Port for Broken {
        fn caps(&self) -> Caps {
            Caps::default()
        }
        fn write(&mut self, _: &[u8]) -> bool {
            true
        }
        fn set_output(&mut self, _: &[u8]) -> bool {
            panic!("nobody needs it");
        }
        fn read(&mut self, _: Duration) -> Option<Vec<u8>> {
            self.1 = self.1.checked_sub(1)?;
            Some(self.0.clone())
        }
        fn get_input(&mut self, _: u8) -> Option<Vec<u8>> {
            panic!("this makes some controllers change their reports");
        }
        fn set_feature(&mut self, _: &[u8]) -> bool {
            panic!("this makes some controllers change their reports");
        }
        fn get_feature(&mut self, _: u8) -> Option<Vec<u8>> {
            panic!("this makes some controllers change their reports");
        }
        fn battery(&mut self, _: &crate::hid::BatteryField) -> Option<(i32, bool)> {
            panic!("this makes some controllers change their reports");
        }
        fn flush(&mut self) {}
        fn pause(&mut self, _: Duration) {}
    }

    /// Answers that are cut or have a wrong byte give a level that can be true, or none. A panic
    /// would close the program.
    #[test]
    fn no_answer_can_break_it() {
        let good: [&[u8]; 14] = [
            &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x16],
            &[0x30, 0x55, 0x60],
            &[0x02, 0x04, 0x04, 0x00, 0x21, 0x01, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64],
            &[0x02, 0x05, 0, 0, 0xc0, 0, 0x2e, 0, 0xd2, 0x3b, 0x2e, 0, 0, 0, 0, 0, 0, 0, 0x66, 0x20, 0, 0x62, 0x64],
            &[0x02, 0x04, 0x03, 0x0a, 0x06, 0, 0, 0, 0, 0, 96],
            &[0x00, 0x01, 0xc1, 0x77, 0xab, 0x55, 0x03, 0x01, 0, 0, 0, 0x28, 0, 0, 0, 0, 0, 4, 2, 0x16],
            &[0x06, 0x0e, 0x0a, 0x01, 1, 1, 1, 1, 2, 3, 4, 5, 6, 96, 2],
            &[
                0x12, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                77,
            ],
            &[0x04, 0x5a, 0xa5, 0x01, 0x01, 0x00, 0x80, 0x02, 0, 0, 0, 0, 0x05],
            &[0x02, 0x15, 0x58, 0x00, 0x50],
            &[0x02, 0xad, 0x68, 0x08, 0x09],
            &[0xb0, 0x12, 0x04, 0, 0, 69, 0, 0, 0, 0, 1],
            b"\x00\xa5\x1a\xcc\x83\xa1c\x0e\xa1e\x00\xa1r\x83\xa2mb\x4d\xa2sb\x00\xa2cs\x00\x69",
            &[0x00, 0xa5, 0x06, 0x04, 0x4f, 0x00, 0xfe],
        ];
        let mut levels = 0;
        let mut check = |answer: Vec<u8>| {
            for pad in PADS {
                for bus in [Bus::Usb, Bus::Bluetooth] {
                    if let Some((Some(level), _)) = (pad.way.read)(&mut Broken(answer.clone(), 2), bus) {
                        assert!(level <= 100, "{}: {answer:02x?}", pad.name);
                        levels += 1;
                    }
                }
            }
            for hear in [steam_2015, steam_2026] {
                steam_slot(&mut Broken(answer.clone(), 2), hear);
            }
        };
        for answer in good {
            for length in [15, 16, 34, 64, 65, 78, 547] {
                let mut full = answer.to_vec();
                full.resize(length.max(answer.len()), 0);
                check(full);
            }
            (0..answer.len()).for_each(|length| check(answer[..length].to_vec()));
            for at in 0..answer.len() {
                for byte in (0..=255).step_by(3) {
                    let mut wrong = answer.to_vec();
                    wrong[at] = byte;
                    check(wrong);
                }
            }
        }
        assert!(levels > 1_000, "{levels}"); // the answers are good enough to get to the level
    }

    #[test]
    fn tables_are_sound() {
        for (i, pad) in PADS.iter().enumerate() {
            let product = (pad.vendor, pad.product);
            assert!(PADS[..i].iter().all(|p| (p.vendor, p.product) != product), "{product:04x?} twice");
            let original = PADS.iter().find(|p| (p.vendor, p.product) == pad.identity).unwrap();
            assert_eq!((original.name, original.kind, original.cable), (pad.name, pad.kind, false), "{product:04x?}");
            // What only listens cannot be given a way to write by mistake.
            assert!(!pad.way.bluetooth || pad.way.access == Access::Listen);
        }
        let mut numbers: Vec<u16> =
            XBOX.iter().flat_map(|(_, products)| products.iter().copied()).chain(XBOX_LOW_ENERGY).collect();
        numbers.sort_unstable();
        assert!(numbers.windows(2).all(|n| n[0] != n[1]));
    }

    #[test]
    fn leaves_the_rest_alone() {
        let everything = [
            caps(1, 5, 64, 48),
            caps(0xff7a, 1, 64, 64),
            caps(0xff7a, 1, 65, 65),
            caps(0xffa0, 1, 64, 64),
            caps(0xfff0, 0x40, 64, 64),
            caps(0xff00, 1, 54, 64),
            caps(0xff00, 1, 65, 65),
        ];
        for (vendor, product) in [
            (0x054c, 0x0268), // DualShock 3
            (0x28de, 0x1102), // Steam Controller of 2015 on its cable
            (0x28de, 0x1302), // Steam Controller of 2026 on its cable
            (0x28de, 0x1205), // Steam Deck
            (0x2dc8, 0x310a), // Ultimate 2C: does not answer (HaloBattery #758)
            (0x2dc8, 0x3106), // Ultimate 2.4G: no level (HaloBattery #759)
            (0x2dc8, 0x3109),
            (0x2dc8, 0x3024), // would have to change its mode (BatteryHub #1234)
            (0x2dc8, 0x202f), // an Xbox controller for Windows
            (0x3537, 0x109b), // G7 Pro: only through a driver of the brand (battery-hub #581)
            (0x3537, 0x109c),
            (0x3537, 0x6701),
            (0x045e, 0x028e), // Vader 3 and 4 Pro, and any Xbox 360 controller
            (0x0f0d, 0x00c1), // HORI, on a cable
        ] {
            assert!(!(DRIVER.supports)(&fake::device_with(vendor, product, &everything, &[])), "{vendor:04x}:{product:04x}");
        }
        // The right device without the right collection.
        assert!(!(DRIVER.supports)(&fake::device(0x3537, 0x1098, caps(1, 5, 15, 0), &[])));
        // Questions only go through USB.
        let mut device = fake::device(0x3537, 0x1098, caps(0xff7a, 1, 65, 65), &[]);
        assert!((DRIVER.supports)(&device));
        device.bus = Bus::Bluetooth;
        assert!(!(DRIVER.supports)(&device));
    }
}
