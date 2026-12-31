//! Mice with CompX electronics: VGN, VXE, ATK, Redragon, Pulsar, LAMZU, G-Wolves, DAREU, HATOR,
//! SCYROX, GravaStar, Dark Project, Corsair Sabre v2 Pro and many more.
//!
//! They all speak in frames of 17 bytes, in report 8 of a collection that only does this:
//!
//! ```text
//! byte 0 report, always 8    byte 1 command         byte 2 status, 0 when it is right
//! bytes 3-4 address          byte 5 data length     bytes 6-15 data
//! byte 16 makes the 17 bytes add up to 0x55
//! ```
//!
//! Command 3 asks the receiver if its mouse is there. Some receivers keep answering with the last
//! level of a mouse that was switched off, so that comes first. Command 4 gives the level in
//! percent, whether it is charging and the voltage.
//!
//! Sources: [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
//! (`kysona.cpp`, `autodetect.cpp`), [HaloBattery](https://github.com/HeyOkay/HaloBattery)
//! (`docs/protocols.md`), [BatteryTray](https://github.com/qu1ncky/BatteryTray) (`oem_mouse.rs`)
//! and the `hid-kysona` driver of Linux.

use super::Driver;
use super::mice::{self, Mouse, mouse};
use crate::hid::{self, Access, Caps, Collection, HidDevice, Port};
use crate::model::Reading;
use std::time::Duration;

pub const DRIVER: Driver =
    Driver { name: "compx", supports: |d| known(d).is_some() && d.has(control) || brand(d).is_some() && is_platform(d), read };

const REPORT: u8 = 0x08;
const LINK: u8 = 0x03;
const POWER: u8 = 0x04;
/// The mouse answers through the air: some take a third of a second.
const WAIT: Duration = Duration::from_millis(500);

#[rustfmt::skip]
const MICE: &[Mouse] = &[
    mouse(0x3554_f55d, 0x3554_f55e, "Redragon wireless mouse"), // M916 PRO 1K, M913, M991, K1NG MAX, G49...
    mouse(0x3554_f5d5, 0x3554_f55e, "Redragon wireless mouse"),
    mouse(0x3554_f54c, 0x3554_f54e, "Redragon M916 PRO 4K"),
    mouse(0x3554_f54f, 0x3554_f54d, "Redragon M916 PRO 4K"),
    mouse(0x3554_f55f, 0x3554_f54e, "Redragon M916 PRO 4K"),
    mouse(0x3554_fb35, 0x3554_fb36, "Redragon M933-ULT"),
    mouse(0x3554_f503, 0x3554_f502, "VGN Dragonfly F1"),
    mouse(0x3554_f505, 0x3554_f506, ""), // VGN and VXE
    mouse(0x3554_f50b, 0x3554_f50a, "VGN wireless mouse"),
    mouse(0x3554_fb3e, 0x3554_fb3d, "VGN Y2 Ultra"),
    mouse(0x3554_fb49, 0,           "VGN Dragonfly F2 Ultra+"),
    mouse(0x3554_fb4a, 0,           "VGN UFO Pro"),
    mouse(0x3554_fb4b, 0,           "VGN UFO Ultra"),
    mouse(0x3554_fb50, 0x3554_fb51, "VGN Dragonfly F1 SE"),
    mouse(0x3554_fb52, 0x3554_fb53, "VGN Y2 Master"),
    mouse(0x3554_fb54, 0x3554_fb55, "VGN Y2 Pro Max"),
    mouse(0x3554_fb56, 0x3554_fb57, "VGN Dragonfly F2 Master"),
    mouse(0x3554_fb58, 0x3554_fb59, "VGN Dragonfly 3 Master"),
    mouse(0x391d_1a05, 0x391d_1005, "VGN Dragonfly 3 Master"),
    mouse(0x391d_102d, 0x391d_1032, "VGN Dragonfly F2 MasterGT"),
    mouse(0x391d_1039, 0x391d_1a33, "VGN Dragonfly 3 MINI SE+"),
    mouse(0x391d_1a1a, 0x391d_101d, "VGN Dragonfly 3 MasterGT"),
    mouse(0x391d_1a2f, 0x391d_1034, "VGN Dragonfly Y2 V2 MasterGT"),
    mouse(0x391d_1a30, 0x391d_1035, "VGN Dragonfly F2 Turbo"),
    mouse(0x391d_1a31, 0x391d_1036, "VGN Dragonfly F2 Turbo+"),
    mouse(0x391d_1a32, 0x391d_1038, "VGN Dragonfly F1 V2 SE+"),
    mouse(0x3554_f58a, 0x3554_f58c, "VXE R1 Pro / Pro Max"),
    mouse(0x3554_f58a, 0x373b_1272, "VXE R1 Pro / Pro Max"),
    mouse(0x3554_f58a, 0x373b_1273, "VXE R1 Pro / Pro Max"),
    mouse(0x3554_f58e, 0x3554_f58f, "VXE R1 SE+"),
    mouse(0x373b_1085, 0x3554_f58f, "VXE R1 SE+"),
    mouse(0x373b_1040, 0x373b_103f, "VXE MAD R"),
    mouse(0x373b_1040, 0x373b_104b, "VXE MAD R"),
    mouse(0x373b_104d, 0x373b_103f, "VXE MAD R"),
    mouse(0x3554_f508, 0x3554_f507, "Pulsar wireless mouse"), // X2 V2, X2H, Xlite V3
    mouse(0x3554_f509, 0x3554_f507, "Pulsar wireless mouse"),
    mouse(0x3554_f50d, 0x3554_f50f, "LAMZU wireless mouse"), // Atlantis, Thorn and Maya
    mouse(0x3554_f510, 0x3554_f50f, "LAMZU wireless mouse"),
    mouse(0x3554_f517, 0x3554_f515, ""), // SCYROX V8S, Attack Shark V8, Cougar Revenger PRO 8K, EWEADN...
    mouse(0x3554_f5f7, 0x3554_f5f6, "SCYROX V6 / V8"),
    mouse(0x3554_f5dc, 0x3554_f5de, "COUGAR Revenger PRO"),
    mouse(0x3554_f5df, 0x3554_f5de, "COUGAR Revenger PRO"),
    mouse(0x3554_f51b, 0x3554_f51a, "Ninjutso Sora 4K"),
    mouse(0x3554_f520, 0,           "Teevolution Terra Pro"),
    mouse(0x3554_f523, 0,           "Teevolution Terra Pro"),
    mouse(0x3554_f524, 0x3554_f526, "Zaopin wireless mouse"),
    mouse(0x3554_f527, 0x3554_f526, "Zaopin wireless mouse"),
    mouse(0x3554_f52d, 0,           "ARDOR GAMING Phantom PRO V2"),
    mouse(0x3554_f539, 0,           "ARDOR GAMING Alpha"),
    mouse(0x3554_f53c, 0x3554_f59a, ""), // ARDOR GAMING Impact PRO, Lunacy One
    mouse(0x3554_f514, 0,           "AJAZZ AJ179 V2"),
    mouse(0x3554_f545, 0,           "AJAZZ AJ139 MAX"),
    mouse(0x3554_f567, 0,           "AJAZZ AJ199 4K"),
    mouse(0x3554_f548, 0,           "GravaStar Mercury M1 Pro"),
    mouse(0x3554_f54b, 0x3554_f549, "GravaStar Mercury X Pro"),
    mouse(0x3554_f575, 0x3554_f576, "GravaStar wireless mouse"),
    mouse(0x3554_f577, 0x3554_f576, "GravaStar wireless mouse"),
    mouse(0x3554_f57c, 0x3554_f57d, ""), // Kysona M600 and others
    mouse(0x3554_f5b9, 0x3554_fb2d, "Dark Project ME5 PRO"),
    mouse(0x3554_f5bc, 0x3554_fb2d, "Dark Project ME5 PRO"),
    mouse(0x3554_fb07, 0,           "Dark Project Nexus Ultra"),
    mouse(0x3554_fb0a, 0,           "Dark Project Novus"),
    mouse(0x3554_fb16, 0x3554_fb14, "Lofree Hypace"),
    mouse(0x3554_fb3f, 0,           "IO by Red Square Aurora PRO"),
    mouse(0x3554_fb40, 0,           "IO by Red Square Aurora PRO"),
    mouse(0x3554_fb5a, 0,           "Red Square Kiro"),
    mouse(0x3554_fb44, 0x3554_fb43, "Attack Shark R11 Ultra"),
    mouse(0x3554_fb5c, 0,           "Kreo Anzu"),
    mouse(0x3770_0200, 0x3770_0100, "Hitscan Hyperlight"),
    mouse(0x3770_0300, 0x3770_0100, "Hitscan Hyperlight"),
    mouse(0x33e4_3854, 0,           "G-Wolves wireless mouse"),
    mouse(0x260d_1114, 0x260d_1117, "DAREU wireless mouse"),
    mouse(0x260d_1114, 0x260d_1143, "DAREU wireless mouse"),
    mouse(0x260d_1154, 0x260d_1196, "DAREU A950 Wing"),
    mouse(0x260d_1115, 0,           "DAREU A950 PRO"),
    mouse(0x260d_1261, 0,           "DAREU AE6 V2"),
    mouse(0x260d_1156, 0,           "DAREU CM610 MAX"),
    mouse(0x379a_3904, 0,           "HATOR Pulsar 3 PRO"),
    mouse(0x379a_3901, 0,           "HATOR Pulsar 3 Ultra"),
    mouse(0x379a_3328, 0,           "HATOR Quasar 3 PRO"),
    mouse(0x379a_0cec, 0,           "HATOR Quasar 3 Ultra"),
    mouse(0x379a_3319, 0,           "HATOR Quasar 3 Ultima"),
    mouse(0x35bb_d3fb, 0x35bb_d3fa, "HECATE wireless mouse"),
    mouse(0x35bb_d3fb, 0x35bb_d3fc, "HECATE wireless mouse"),
    mouse(0x35bb_d3fb, 0x35bb_d3fd, "HECATE wireless mouse"),
    mouse(0x1b1c_2b2a, 0x1b1c_2b28, "Corsair Sabre v2 Pro Ultralight Wireless"),
    mouse(0x1b1c_2b34, 0x1b1c_2b29, "Corsair Sabre v2 Pro Wireless MG"),
    mouse(0x1b1c_2b35, 0x1b1c_2b25, "Corsair Sabre v2 Pro Wireless CF"),
    mouse(0x046a_0330, 0,           "CHERRY XTRFY wireless mouse"),
    mouse(0x3738_00ae, 0,           "ENDORFY LIV Plus Wireless"),
    mouse(0x3299_00a7, 0,           "ENDORFY LIV Plus Wireless"),
    mouse(0x3299_00a6, 0,           "ENDORFY LIV Plus Wireless"),
    mouse(0x3738_00b0, 0,           "ENDORFY LIV Wireless"),
    mouse(0x3738_00b1, 0,           "ENDORFY LIV Wireless"),
    mouse(0x3738_00b2, 0,           "ENDORFY LIV Wireless"),
    mouse(0x14a5_c018, 0,           "i-Rocks M49R"),
    mouse(0x3662_2012, 0,           "Pwnage Symm 3"),
    mouse(0x25aa_400f, 0,           "Philips Evnia wireless mouse"),
];

/// Brands whose other mice are recognised by their collections.
const BRANDS: &[(u16, &str)] = &[
    (0x3554, ""),
    (0x373b, "ATK"),
    (0x3710, "Pulsar"),
    (0x33e4, "G-Wolves"),
    (0x3770, "Hitscan"),
    (0x391d, "VGN"),
    (0x260d, "DAREU"),
    (0x379a, "HATOR"),
    (0x35bb, "HECATE"),
];

fn known(device: &HidDevice) -> Option<Reading> {
    mice::known(MICE, device)
}

fn brand(device: &HidDevice) -> Option<&'static str> {
    BRANDS.iter().find(|(vendor, _)| *vendor == device.vendor).map(|(_, brand)| *brand)
}

/// The exact length matters: keyboards have the same collection with 20 bytes, and a question from
/// here wakes them up again and again.
fn control(c: &Collection) -> bool {
    c.caps == Caps { page: 0xff02, usage: 0x0002, input: 17, output: 17, feature: 0 }
}

/// What all the mice of this platform show together, and nobody else.
fn is_platform(device: &HidDevice) -> bool {
    device.has(|c| control(c) && device.has(|other| other.interface == c.interface && neighbour(other))) && mice::is_mouse(device)
}

fn neighbour(c: &Collection) -> bool {
    c.caps == Caps { page: 0xff04, usage: 0x0002, input: 0, output: 0, feature: 8 }
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let reading = known(device).unwrap_or_else(|| mice::unknown(device, brand(device).unwrap_or("")));
    let Some(mut port) = device.open(Access::Talk, control) else { return vec![reading] };
    let port = &mut *port;
    // Some receivers of ATK only take what comes through the control pipe.
    let stubborn = device.vendor == 0x373b;
    let link = if reading.wired { None } else { ask(port, LINK, stubborn) };
    if link.is_some_and(|data| data[0] == 0) {
        return vec![reading];
    }
    let mut answer = ask(port, POWER, stubborn);
    if answer.is_none() && (reading.wired || link.is_some()) {
        answer = ask(port, POWER, stubborn);
    }
    match answer.and_then(level) {
        Some((level, charging)) => vec![reading.level(level).power(mice::power(charging, level))],
        None => vec![reading],
    }
}

fn ask(port: &mut dyn Port, command: u8, stubborn: bool) -> Option<[u8; 10]> {
    let request = request(command);
    port.flush();
    if !port.write(&request) && !(stubborn && port.set_output(&request)) {
        return None;
    }
    hid::wait_for(port, WAIT, &mut |r| answer(r, command))
}

/// A question: just the command and what makes it add up.
pub fn request(command: u8) -> [u8; 17] {
    let mut frame = [0; 17];
    frame[0] = REPORT;
    frame[1] = command;
    frame[16] = 0x55 - REPORT - command;
    frame
}

/// The ten bytes of data of the answer to `command`. Also the mice of [`super::areson`] answer
/// like this, but in report 9.
pub fn answer(report: &[u8], command: u8) -> Option<[u8; 10]> {
    let frame: &[u8; 17] = report.get(..17)?.try_into().ok()?;
    let sum = frame.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    // Some receivers send the question back before the answer.
    let echo = *frame == request(command);
    let right = matches!(frame[0], 0x08 | 0x09) && frame[1] == command && frame[2] == 0 && sum == 0x55 && !echo;
    right.then(|| std::array::from_fn(|i| frame[6 + i]))
}

fn level(data: [u8; 10]) -> Option<(u8, bool)> {
    let [level, charging, high, low, ..] = data;
    let charging = charging != 0;
    // An empty battery still has a voltage. Without one, it is a receiver that lost its mouse.
    let there = level > 0 || charging || u16::from_be_bytes([high, low]) > 2_500;
    (level <= 100 && there).then_some((level, charging))
}

#[cfg(test)]
mod tests {
    use super::super::mice::hex;
    use super::*;
    use crate::hid::{fake, fake::Step::*};
    use crate::model::Power;

    const CONTROL: Caps = Caps { page: 0xff02, usage: 0x0002, input: 17, output: 17, feature: 0 };
    const UPDATES: Caps = Caps { page: 0xff04, usage: 0x0002, input: 0, output: 0, feature: 8 };
    const POINTER: Caps = Caps { page: 0x0001, usage: 0x0002, input: 8, output: 0, feature: 0 };

    fn ask_link() -> fake::Step {
        Write(hex("08 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 4a"))
    }

    fn ask_power() -> fake::Step {
        Write(hex("08 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 49"))
    }

    fn there() -> fake::Step {
        Input(hex("08 03 00 00 00 01 01 a5 7c 2d 00 00 00 00 00 00 fa"))
    }

    fn mouse_with(vendor: u16, product: u16, steps: &[fake::Step]) -> HidDevice {
        fake::device_with(vendor, product, &[POINTER, CONTROL, UPDATES], steps)
    }

    /// Frames that owners of each mouse captured, with what the program of the brand showed.
    #[test]
    fn reads_real_mice() {
        for (vendor, product, frame, level, power) in [
            // VXE MAD R on its receiver, LAMZU Maya, Dark Project ME5 PRO, G-Wolves Warg, VXE R1 Pro Max.
            (0x373b, 0x1040, "08 04 00 00 00 02 64 00 10 5d 00 00 00 00 00 00 76", 100, Power::OnBattery),
            (0x3554, 0xf510, "08 04 00 00 00 02 64 00 10 5d 00 00 00 00 00 00 76", 100, Power::OnBattery),
            (0x3554, 0xf5bc, "08 04 00 00 00 02 1e 00 0e 88 00 00 00 00 00 00 93", 30, Power::OnBattery),
            (0x33e4, 0x3854, "08 04 00 00 00 02 50 00 0f ad 00 00 00 00 00 00 3b", 80, Power::OnBattery),
            (0x3554, 0xf505, "08 04 00 00 00 02 19 00 0e 46 00 00 00 00 00 00 da", 25, Power::OnBattery),
            // Redragon M916 PRO 4K, and an ATK receiver charging with a power bank.
            (0x3554, 0xf54f, "08 04 00 00 00 02 46 00 0f 8c 00 00 00 00 00 00 66", 70, Power::OnBattery),
            (0x373b, 0x1040, "08 04 00 00 00 02 5f 01 0f f0 00 00 00 00 00 00 e8", 95, Power::Charging),
        ] {
            let device = mouse_with(vendor, product, &[ask_link(), there(), ask_power(), Input(hex(frame))]);
            assert!((DRIVER.supports)(&device));
            let readings = read(&device);
            assert_eq!((readings[0].level, readings[0].power), (Some(level), power), "{vendor:04x}:{product:04x}");
            assert_eq!(device.fake.unwrap().left(), 0);
        }
    }

    #[test]
    fn the_cable_and_the_receiver_are_the_same_mouse() {
        // VXE MAD R on its cable. It is not asked if it is there.
        let steps = [ask_power(), Input(hex("08 04 00 00 00 02 5f 01 10 7a 00 00 00 00 00 00 5d"))];
        let reading = read(&mouse_with(0x373b, 0x103f, &steps)).remove(0);
        assert_eq!((reading.level, reading.power, reading.wired), (Some(95), Power::Charging, true));
        assert_eq!(reading.id, "373b:1040");
        // Other vendor on the cable.
        assert_eq!(known(&mouse_with(0x373b, 0x1272, &[])).unwrap().id, "3554:f58a");
        assert_eq!(known(&mouse_with(0x3554, 0xf5d5, &[])).unwrap().id, "3554:f55d");
    }

    #[test]
    fn a_mouse_that_is_off_is_not_asked_for_its_level() {
        let device = mouse_with(0x3554, 0xf55d, &[ask_link(), Input(hex("08 03 00 00 00 01 00 a5 7c 2d 00 00 00 00 00 00 fb"))]);
        let reading = read(&device).remove(0);
        assert_eq!((reading.level, reading.certain, reading.name.as_str()), (None, true, "Redragon wireless mouse"));
        // Nobody says anything at all.
        let silent = mouse_with(0x3554, 0xf55d, &[ask_link(), Silence, ask_power(), Silence]);
        assert_eq!(read(&silent)[0].level, None);
        assert_eq!(silent.fake.unwrap().left(), 0);
    }

    #[test]
    fn answers_for_others_are_ignored() {
        let device = mouse_with(
            0x3554,
            0xf5bc,
            &[
                ask_link(),
                Silence, // it does not know this question, so the level is asked anyway
                ask_power(),
                Input(hex("08 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 49")), // our own question
                Input(hex("08 0a 00 00 00 01 40 00 00 00 00 00 00 00 00 00 02")), // it tells that something changed
                Input(hex("08 04 00 00 00 02 5f 01 10 7a 00 00 00 00 00 00 5e")), // it does not add up
                Input(hex("08 04 01 00 00 02 5f 01 10 7a 00 00 00 00 00 00 5c")), // an error
                Input(hex("08 04 00 00 00 02 3c 00 0f 61 00 00 00 00 00 00 a7")), // wrong again
                Input(hex("08 04 00 00 00 02 3c 00 0f 61 00 00 00 00 00 00 9b")),
            ],
        );
        assert_eq!(read(&device)[0].level, Some(60));
    }

    /// The receiver 373B:1278 of ATK, that takes no output reports.
    struct Stubborn(Option<Vec<u8>>);

    impl Port for Stubborn {
        fn caps(&self) -> Caps {
            CONTROL
        }
        fn write(&mut self, _: &[u8]) -> bool {
            false
        }
        fn set_output(&mut self, report: &[u8]) -> bool {
            assert_eq!(report, request(POWER));
            self.0 = Some(hex("08 04 00 00 00 02 4b 00 10 3a 00 00 00 00 00 00 b2"));
            true
        }
        fn read(&mut self, _: Duration) -> Option<Vec<u8>> {
            self.0.take()
        }
        fn get_input(&mut self, _: u8) -> Option<Vec<u8>> {
            None
        }
        fn set_feature(&mut self, _: &[u8]) -> bool {
            false
        }
        fn get_feature(&mut self, _: u8) -> Option<Vec<u8>> {
            None
        }
        fn flush(&mut self) {}
        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn stubborn_receivers_are_asked_through_the_control_pipe() {
        assert_eq!(ask(&mut Stubborn(None), POWER, true).and_then(level), Some((75, false)));
        assert_eq!(ask(&mut Stubborn(None), POWER, false), None);
    }

    #[test]
    fn a_mouse_of_these_brands_needs_no_table() {
        let answer = Input(hex("08 04 00 00 00 02 50 00 10 3e 00 00 00 00 00 00 a9"));
        let mut device = mouse_with(0x373b, 0x11fe, &[ask_link(), there(), ask_power(), Silence, ask_power(), answer]);
        device.label = "Wireless mouse 8k NANO dongle-L".into();
        let reading = read(&device).remove(0);
        assert_eq!((reading.level, reading.certain, reading.name.as_str()), (Some(80), false, "ATK wireless mouse"));
    }

    #[test]
    fn impossible_levels_are_not_shown() {
        let data = |level, charging, high, low| [level, charging, high, low, 0, 0, 0, 0, 0, 0];
        assert_eq!(level(data(0, 0, 0, 0)), None);
        assert_eq!(level(data(101, 0, 16, 0)), None);
        assert_eq!(level(data(0, 0, 0x0c, 0x80)), Some((0, false)));
        assert_eq!(level(data(0, 1, 0, 0)), Some((0, true)));
        assert_eq!(level(data(100, 2, 0, 0)), Some((100, true)));
    }

    #[test]
    fn only_these_mice_are_asked() {
        mice::check(MICE);
        let device = |vendor, product, all: &[Caps]| fake::device_with(vendor, product, all, &[]);
        // Any mouse of these brands with the whole set of collections.
        assert!((DRIVER.supports)(&device(0x3554, 0x1234, &[POINTER, CONTROL, UPDATES])));
        assert!(!(DRIVER.supports)(&device(0x3554, 0x1234, &[POINTER, CONTROL])));
        assert!(!(DRIVER.supports)(&device(0x3554, 0x1234, &[CONTROL, UPDATES])));
        assert!(!(DRIVER.supports)(&device(0x1234, 0x1234, &[POINTER, CONTROL, UPDATES])));
        // Keyboards that wake up with every question, also with the number of an IO mouse.
        let keyboard = Caps { input: 20, output: 20, ..CONTROL };
        for product in [0xfa09, 0xfa07, 0xfb40] {
            assert!(!(DRIVER.supports)(&device(0x3554, product, &[POINTER, keyboard, UPDATES])));
        }
        // The same collection in Edifier headsets.
        let headset = Caps { input: 64, output: 64, ..CONTROL };
        assert!(!(DRIVER.supports)(&device(0x35bb, 0xa009, &[headset])));
        assert!(!(DRIVER.supports)(&device(0x3554, 0xf55d, &[POINTER])));
    }
}
