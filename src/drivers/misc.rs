//! Headsets of many brands, and the mice and keyboards that some of them make.
//!
//! None of these brands has enough wireless products for a module of its own. What they have in
//! common is only that one or two short questions are enough. Each function below tells how its
//! family works. The answers were compared with the ones in these projects:
//! <https://github.com/krisgfx9/Wireless-Device-Battery-Monitor>,
//! <https://github.com/HeyOkay/HaloBattery>,
//! <https://github.com/Sapd/HeadsetControl> and
//! <https://github.com/battery-hub/battery-hub>. When the bytes were first found by somebody
//! else, the link is next to them.
//!
//! Left out on purpose: the first INZONE H7 and H9 and the EPOS GSP 370, which use a serial
//! port; the Poly receivers, which want a session opened first; and the receivers with an
//! Actions chip (vendor 10D6), where a report 55 can start a firmware update.

use super::{Driver, id_of};
use crate::hid::{self, Access, Bus, Caps, HidDevice, Port};
use crate::model::{Kind, Power, Reading, Trust};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "misc", supports: |d| product(d).is_some(), read };

/// Products that are asked in the same way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Family {
    Airoha,
    TurtleBeach,
    AlienHeadset,
    /// Bytes of the answer with the level and with the charger, and from which value it is charging.
    AlienMouse {
        level: usize,
        charger: usize,
        from: u8,
    },
    AlienKeyboard,
    Inzone,
    InzoneBuds,
    InzoneMouse,
    PlayStationLink,
    OldQuantum,
    Quantum,
    SynMaxAir,
    KoneProAir,
    KoneXpAir,
    Epos,
    Jabra {
        /// Address of the headset: 4 behind a receiver, 8 on its own cable.
        to: u8,
        usage: u16,
    },
    /// What the state 0 means, which is different in each product.
    Blk(Option<Power>),
    MchoseMc,
    MsiMouse,
    MsiPro,
    LenovoVoip,
    LegionM410,
    Moondrop,
    Fractal,
    Hecate,
}

use Family::*;

struct Product {
    vendor: u16,
    product: u16,
    /// Number of its receiver. The cable of a device has another one.
    receiver: u16,
    cable: bool,
    kind: Kind,
    name: &'static str,
    /// What it must call itself, when the same number is used for something else.
    label: Option<&'static str>,
    family: Family,
    /// Somebody has read exactly this product.
    proven: bool,
}

const fn p(vendor: u16, product: u16, name: &'static str, family: Family) -> Product {
    Product { vendor, product, receiver: product, cable: false, kind: Kind::Headset, name, label: None, family, proven: true }
}

impl Product {
    const fn mouse(self) -> Self {
        Product { kind: Kind::Mouse, ..self }
    }

    const fn keyboard(self) -> Self {
        Product { kind: Kind::Keyboard, ..self }
    }

    const fn cable_of(self, receiver: u16) -> Self {
        Product { receiver, cable: true, ..self }
    }

    /// On its cable, and its receiver is one that works with many headsets.
    const fn on_cable(self) -> Self {
        Product { cable: true, ..self }
    }

    const fn called(self, label: &'static str) -> Self {
        Product { label: Some(label), ..self }
    }

    const fn unproven(self) -> Self {
        Product { proven: false, ..self }
    }
}

const LINK_390: Family = Jabra { to: 4, usage: 5 };
const LINK_380: Family = Jabra { to: 4, usage: 1 };
const JABRA_USB: Family = Jabra { to: 8, usage: 1 };
const JABRA_USB_NEW: Family = Jabra { to: 8, usage: 5 };
const BLK: Family = Blk(None);
const AW610M: Family = AlienMouse { level: 11, charger: 7, from: 1 };
const AW620M: Family = AlienMouse { level: 11, charger: 12, from: 1 };
const AW720M: Family = AlienMouse { level: 6, charger: 5, from: 2 };

const PRODUCTS: &[Product] = &[
    p(0x3329, 0x4b19, "Audeze Maxwell", Airoha),
    p(0x3329, 0x4b1a, "Audeze Maxwell", Airoha).cable_of(0x4b19),
    p(0x3329, 0x4b18, "Audeze Maxwell (Xbox)", Airoha),
    p(0x3329, 0x4b1e, "Audeze Maxwell (Xbox)", Airoha).cable_of(0x4b18),
    p(0x3329, 0x4b29, "Audeze Maxwell 2", Airoha),
    p(0x3329, 0x4b2a, "Audeze Maxwell 2", Airoha).cable_of(0x4b29),
    p(0x3329, 0x4b28, "Audeze Maxwell 2 (Xbox)", Airoha),
    p(0x3329, 0x4b2e, "Audeze Maxwell 2 (Xbox)", Airoha).cable_of(0x4b28).unproven(),
    p(0x3329, 0x4ba9, "Audeze Maxwell 2 ANC", Airoha),
    p(0x3329, 0x4ba8, "Audeze Maxwell 2 ANC (Xbox)", Airoha).unproven(),
    p(0x34f0, 0x3210, "Skullcandy PLYR", Airoha),
    p(0x34f0, 0x3311, "Skullcandy PLYR", Airoha).unproven(),
    p(0x34f0, 0x5310, "Skullcandy Crusher PLYR 720", Airoha),
    p(0x34f0, 0x5320, "Skullcandy Crusher PLYR 720X", Airoha).unproven(),
    p(0x34f0, 0x3221, "Skullcandy SLYR Pro Wireless (Xbox)", Airoha).unproven(),
    p(0x34f0, 0x3223, "Skullcandy SLYR Pro Wireless", Airoha).unproven(),
    p(0x0ecb, 0x20d9, "AKG N9 Hybrid", Airoha),
    p(0x3738, 0x0072, "ENDORFY Viro Wireless", Airoha).unproven(),
    p(0x10f5, 0x2280, "Turtle Beach Stealth 500", Airoha),
    p(0x10f5, 0x229b, "Turtle Beach Stealth Pro II", TurtleBeach),
    p(0x10f5, 0x229d, "Turtle Beach Stealth Pro II", TurtleBeach).unproven(),
    p(0x10f5, 0x229e, "Turtle Beach Stealth Pro II", TurtleBeach).cable_of(0x229b),
    p(0x10f5, 0x2283, "Turtle Beach Stealth Pro II (Xbox)", TurtleBeach),
    p(0x10f5, 0x2285, "Turtle Beach Stealth Pro II (Xbox)", TurtleBeach),
    p(0x10f5, 0x2286, "Turtle Beach Stealth Pro II (Xbox)", TurtleBeach).cable_of(0x2285).unproven(),
    p(0x10f5, 0x2287, "Turtle Beach Stealth Pro II (PC)", TurtleBeach),
    p(0x10f5, 0x2288, "Turtle Beach Stealth Pro II (PC)", TurtleBeach).unproven(),
    p(0x10f5, 0x2289, "Turtle Beach Stealth Pro II (PC)", TurtleBeach).cable_of(0x2287).unproven(),
    p(0x10f5, 0x225e, "Turtle Beach Atlas Air", TurtleBeach),
    p(0x10f5, 0x2260, "Turtle Beach Atlas Air", TurtleBeach).cable_of(0x225e).unproven(),
    p(0x10f5, 0x2232, "Turtle Beach Stealth 600X Gen 3", TurtleBeach),
    p(0x10f5, 0x2235, "Turtle Beach Stealth 600X Gen 3", TurtleBeach).cable_of(0x2232).unproven(),
    p(0x10f5, 0x223c, "Turtle Beach Stealth 600X Gen 3", TurtleBeach),
    p(0x10f5, 0x2275, "Turtle Beach Stealth 600X Gen 3", TurtleBeach).unproven(),
    p(0x10f5, 0x224c, "Turtle Beach Stealth 600PC Gen 3", TurtleBeach),
    p(0x10f5, 0x224e, "Turtle Beach Stealth 600PC Gen 3", TurtleBeach).cable_of(0x224c).unproven(),
    p(0x10f5, 0x225a, "Turtle Beach Stealth 600PC Gen 3", TurtleBeach).unproven(),
    p(0x10f5, 0x2238, "Turtle Beach Stealth 600P Gen 3", TurtleBeach).unproven(),
    p(0x10f5, 0x2242, "Turtle Beach Stealth 600P Gen 3", TurtleBeach).unproven(),
    // These answered, but only on computers where Swarm II had been running.
    p(0x10f5, 0x2251, "Turtle Beach Stealth 700X Gen 3", TurtleBeach).unproven(),
    p(0x10f5, 0x2253, "Turtle Beach Stealth 700X Gen 3", TurtleBeach).cable_of(0x2251).unproven(),
    p(0x10f5, 0x2262, "Turtle Beach Stealth 700PC Gen 3", TurtleBeach).unproven(),
    p(0x10f5, 0x2264, "Turtle Beach Stealth 700PC Gen 3", TurtleBeach).cable_of(0x2262).unproven(),
    p(0x10f5, 0x226b, "Turtle Beach Stealth 700P Gen 3", TurtleBeach).unproven(),
    p(0x10f5, 0x2250, "Turtle Beach Stealth 700 Gen 3", TurtleBeach).unproven(),
    p(0x10f5, 0x2267, "Turtle Beach Stealth 700X Gen 3", TurtleBeach).unproven(),
    p(0x10f5, 0x5017, "Turtle Beach Kone XP Air", KoneXpAir).mouse(),
    p(0x1e7d, 0x2cb6, "ROCCAT Kone XP Air", KoneXpAir).mouse(),
    p(0x1e7d, 0x2cb2, "ROCCAT Kone XP Air", KoneXpAir).mouse().cable_of(0x2cb6),
    p(0x1e7d, 0x2c8e, "ROCCAT Kone Pro Air", KoneProAir).mouse(),
    p(0x1e7d, 0x2c92, "ROCCAT Kone Pro Air", KoneProAir).mouse().cable_of(0x2c8e),
    p(0x1e7d, 0x3a3f, "ROCCAT Syn Max Air", SynMaxAir),
    p(0x413c, 0xa515, "Alienware AW920H", AlienHeadset),
    p(0x413c, 0xa529, "Alienware Pro Wireless Headset", AlienHeadset),
    p(0x413c, 0xa528, "Alienware Pro Wireless Headset", AlienHeadset).cable_of(0xa529),
    p(0x413c, 0x211d, "Alienware Pro Wireless Keyboard", AlienKeyboard).keyboard(),
    p(0x413c, 0x302d, "Alienware AW620M", AW620M).mouse(),
    p(0x413c, 0x302e, "Alienware AW620M", AW620M).mouse().cable_of(0x302d).unproven(),
    p(0x413c, 0x3029, "Alienware AW720M", AW720M).mouse(),
    p(0x0461, 0x4ec0, "Alienware AW610M", AW610M).mouse(),
    p(0x0461, 0x4e9d, "Alienware AW610M", AW610M).mouse().cable_of(0x4ec0),
    p(0x054c, 0x0ebf, "Sony INZONE H5", Inzone),
    p(0x054c, 0x0fa8, "Sony INZONE H9 II", Inzone),
    p(0x054c, 0x0ec2, "Sony INZONE Buds", InzoneBuds),
    p(0x054c, 0x0faf, "Sony INZONE Mouse-A", InzoneMouse).mouse(),
    p(0x054c, 0x0fae, "Sony INZONE Mouse-A", InzoneMouse).mouse().cable_of(0x0faf),
    p(0x054c, 0x0ecc, "Sony PULSE (PlayStation Link)", PlayStationLink),
    p(0x0ecb, 0x206b, "JBL Quantum 350 Wireless", OldQuantum),
    p(0x0ecb, 0x2047, "JBL Quantum 350 Wireless", OldQuantum).unproven(),
    p(0x0ecb, 0x2115, "JBL Quantum 360 Wireless", OldQuantum),
    p(0x0ecb, 0x203c, "JBL Quantum 600", OldQuantum).unproven(),
    p(0x0ecb, 0x205c, "JBL Quantum 610 Wireless", OldQuantum),
    p(0x0ecb, 0x203e, "JBL Quantum 800", OldQuantum),
    p(0x0ecb, 0x2069, "JBL Quantum 810 Wireless", OldQuantum),
    p(0x0ecb, 0x2088, "JBL Quantum 910 Wireless", OldQuantum),
    p(0x0ecb, 0x20a2, "JBL Quantum 910P Wireless", OldQuantum),
    p(0x0ecb, 0x218d, "JBL Quantum 520 Wireless", Quantum).unproven(),
    p(0x0ecb, 0x218e, "JBL Quantum 520 Wireless", Quantum).cable_of(0x218d).unproven(),
    p(0x0ecb, 0x21a7, "JBL Quantum 520X Wireless", Quantum).unproven(),
    p(0x0ecb, 0x21a9, "JBL Quantum 520X Wireless", Quantum).cable_of(0x21a7).unproven(),
    p(0x0ecb, 0x2125, "JBL Quantum 650 Wireless", Quantum),
    p(0x0ecb, 0x2126, "JBL Quantum 650 Wireless", Quantum).cable_of(0x2125).unproven(),
    p(0x0ecb, 0x213b, "JBL Quantum 650X Wireless", Quantum),
    p(0x0ecb, 0x213d, "JBL Quantum 650X Wireless", Quantum).cable_of(0x213b).unproven(),
    p(0x0ecb, 0x219a, "JBL Quantum 850 Wireless", Quantum).unproven(),
    p(0x0ecb, 0x219b, "JBL Quantum 850 Wireless", Quantum).cable_of(0x219a).unproven(),
    p(0x0ecb, 0x2127, "JBL Quantum 950 Wireless", Quantum),
    p(0x0ecb, 0x2128, "JBL Quantum 950 Wireless", Quantum).cable_of(0x2127).unproven(),
    p(0x0ecb, 0x213e, "JBL Quantum 950X Wireless", Quantum).unproven(),
    p(0x0ecb, 0x2140, "JBL Quantum 950X Wireless", Quantum).cable_of(0x213e).unproven(),
    p(0x1395, 0x0303, "EPOS H3PRO Hybrid", Epos),
    p(0x1395, 0x0101, "EPOS H3PRO Hybrid", Epos).cable_of(0x0303),
    p(0x0b0e, 0x2e51, "Jabra headset (Link 390)", LINK_390),
    p(0x0b0e, 0x2e56, "Jabra headset (Link 390)", LINK_390),
    p(0x0b0e, 0x2e57, "Jabra headset (Link 390)", LINK_390),
    p(0x0b0e, 0x2e50, "Jabra headset (Link 390)", LINK_390).unproven(),
    p(0x0b0e, 0x24c7, "Jabra headset (Link 380)", LINK_380),
    p(0x0b0e, 0x24c8, "Jabra headset (Link 380)", LINK_380).unproven(),
    p(0x0b0e, 0x24c9, "Jabra headset (Link 380)", LINK_380).unproven(),
    p(0x0b0e, 0x24ca, "Jabra headset (Link 380)", LINK_380).unproven(),
    p(0x0b0e, 0x24e9, "Jabra headset (Link 380)", LINK_380).unproven(),
    p(0x0b0e, 0x245e, "Jabra headset (Link 370)", LINK_380),
    p(0x0b0e, 0x245d, "Jabra headset (Link 370)", LINK_380).unproven(),
    p(0x0b0e, 0x24ae, "Jabra headset (Link 370)", LINK_380).unproven(),
    p(0x0b0e, 0x2517, "Jabra Evolve2 65 Flex", JABRA_USB).on_cable(),
    p(0x0b0e, 0x2518, "Jabra Evolve2 65 Flex", JABRA_USB).on_cable().unproven(),
    p(0x0b0e, 0x2519, "Jabra Evolve2 65 Flex", JABRA_USB).on_cable(),
    p(0x0b0e, 0x2546, "Jabra Evolve3 75", JABRA_USB_NEW).on_cable().unproven(),
    p(0x0b0e, 0x2547, "Jabra Evolve3 75", JABRA_USB_NEW).on_cable().unproven(),
    p(0x0b0e, 0x2548, "Jabra Evolve3 75", JABRA_USB_NEW).on_cable(),
    p(0x3142, 0x00c3, "Fifine AmpliGame HT6", BLK),
    p(0x3837, 0x6045, "MCHOSE X9", BLK),
    p(0x3837, 0x600a, "MCHOSE V9 Turbo+", BLK),
    p(0x3837, 0x6009, "MCHOSE V9 Turbo", BLK).unproven(),
    p(0x3837, 0x600d, "MCHOSE V9 Turbo", BLK).unproven(),
    p(0x291d, 0x385d, "MCHOSE V9 PRO", Blk(Some(Power::OnBattery))),
    p(0x3837, 0x6011, "MCHOSE V9 Pro 2", MchoseMc),
    p(0x3837, 0x6013, "MCHOSE R9", MchoseMc).unproven(),
    p(0x373b, 0x1262, "ATK N9 V2 Ultimate", BLK),
    p(0x373b, 0x12d4, "ATK N9 V2 PRO", BLK).unproven(),
    p(0x373b, 0x12d6, "ATK N9 V2 Ultra", BLK),
    p(0x38a6, 0x0001, "AULA A7Pro", Blk(Some(Power::Charging))).called("AULA-A7Pro"),
    p(0x36f9, 0xc001, "XIBERIA K03S", BLK).called("XIBERIA K03S Wireless 7.1"),
    p(0x35bb, 0xa00b, "HECATE G5 Max", Hecate),
    p(0x35bb, 0xa211, "HECATE G5 Max", Hecate).cable_of(0xa00b),
    p(0x36bc, 0x0001, "Fractal Design Scape", Fractal),
    p(0x36bc, 0x2001, "Fractal Design Scape", Fractal).cable_of(0x0001),
    p(0x35d8, 0x0133, "Moondrop GM01 Pro", Moondrop),
    p(0x17ef, 0xa07d, "Lenovo Wireless VoIP Headset", LenovoVoip),
    p(0x17ef, 0x6198, "Lenovo Legion M410", LegionM410).mouse(),
    p(0x17ef, 0x6197, "Lenovo Legion M410", LegionM410).mouse().cable_of(0x6198),
    p(0x0db0, 0x9e22, "MSI VERSA 300 ELITE WIRELESS", MsiMouse).mouse(),
    p(0x0db0, 0x0d3c, "MSI CLUTCH GM31 LIGHTWEIGHT WIRELESS", MsiMouse).mouse(),
    p(0x0db0, 0x0d3b, "MSI CLUTCH GM31 LIGHTWEIGHT WIRELESS", MsiMouse).mouse().cable_of(0x0d3c).unproven(),
    p(0x0db0, 0x1fc6, "MSI VERSA PRO WIRELESS", MsiPro).mouse(),
    p(0x0db0, 0x1620, "MSI STRIKE PRO WIRELESS", MsiPro).keyboard(),
];

impl Family {
    /// The collection that takes the question.
    fn channel(self, c: &Caps) -> bool {
        let at = |page, usage| c.page == page && c.usage == usage;
        let talks = |input, output| c.input >= input && c.output >= output;
        match self {
            Airoha | TurtleBeach | AlienHeadset => at(0xff13, 0x0001) && talks(62, 62),
            AlienMouse { .. } => at(0xff00, 0x0001) && talks(65, 65),
            AlienKeyboard => at(0xff00, 0x0001) && c.input >= 65 && c.feature >= 65,
            Inzone | InzoneBuds => (at(0xff04, 0x0001) || at(0xff04, 0x0002)) && talks(64, 64),
            InzoneMouse => (at(0xff90, 0xff00) || at(0xff00, 0x0001)) && talks(65, 65),
            PlayStationLink => at(0xff01, 0x0020) && c.feature >= 64,
            OldQuantum => {
                (at(0x0001, 0x0000) || at(0x0001, 0x0001) || at(0xff13, 0x0001) || at(0xff00, 0x0001)) && c.feature >= 2
            }
            Quantum => at(0xff12, 0x0001) && c.input >= 64 && c.feature >= 64,
            SynMaxAir => at(0xff00, 0x0001) && talks(65, 65),
            KoneProAir => (at(0xff00, 0x0001) || at(0xff13, 0x0001)) && talks(65, 65),
            KoneXpAir => at(0xff03, 0xff00) && c.feature == 30,
            Epos => at(0xffff, 0x0001) && talks(64, 64),
            Jabra { usage, .. } => at(0xff00, usage) && talks(64, 64),
            Blk(_) => at(0xff90, 0x0001) && talks(64, 64),
            MchoseMc => at(0xff07, 0x0222) && talks(64, 64),
            MsiMouse => (at(0xff00, 0x0001) || at(0xff0d, 0x00b0)) && talks(65, 65),
            MsiPro => at(0x00ff, 0x0001) && talks(65, 65),
            LenovoVoip => at(0xff07, 0x0222) && c.input >= 61 && c.feature >= 61,
            LegionM410 => at(0xff1c, 0x0092) && talks(64, 64),
            Moondrop => at(0x000c, 0x0001) && talks(10, 4),
            Fractal => at(0xff00, 0x0001) && talks(24, 4),
            Hecate => at(0xff02, 0x0002) && talks(64, 64),
        }
    }
}

fn product(device: &HidDevice) -> Option<&'static Product> {
    let known = PRODUCTS.iter().find(|p| device.is(p.vendor, p.product) && p.label.is_none_or(|label| device.label == label))?;
    (device.bus == Bus::Usb && device.has(|c| known.family.channel(&c.caps))).then_some(known)
}

struct Battery {
    level: u8,
    /// Nothing when the device does not say it.
    power: Option<Power>,
    trust: Trust,
}

fn battery(level: u8, power: Option<Power>, trust: Trust) -> Option<Battery> {
    (level <= 100).then_some(Battery { level, power, trust })
}

fn exact(level: u8, power: Option<Power>) -> Option<Battery> {
    battery(level, power, Trust::Exact)
}

fn charging(yes: bool) -> Option<Power> {
    Some(if yes { Power::Charging } else { Power::OnBattery })
}

/// For the ones that only know whether they have a cable.
fn plugged(cable: bool, level: u8) -> Option<Power> {
    Some(match (cable, level) {
        (false, _) => Power::OnBattery,
        (true, 100) => Power::Full,
        (true, _) => Power::Charging,
    })
}

const fn ms(time: u64) -> Duration {
    Duration::from_millis(time)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    let Some(p) = product(device) else { return Vec::new() };
    let mut reading = Reading::new(id_of(p.vendor, p.receiver), p.name, p.kind).wired(p.cable);
    if !p.proven {
        reading = reading.unsure();
    }
    let access = if matches!(p.family, OldQuantum | KoneXpAir | PlayStationLink) { Access::Features } else { Access::Talk };
    // HECATE has three collections that look the same. Two of them refuse the question at once.
    let found = device.collections.iter().filter(|c| p.family.channel(&c.caps)).find_map(|this| {
        let mut port = device.open(access, |c| std::ptr::eq(c, this))?;
        ask(&mut *port, p)
    });
    let Some(b) = found else { return vec![reading] };
    let unknown = match b.level {
        _ if !p.cable => Power::OnBattery,
        100 => Power::Full,
        _ => Power::Charging,
    };
    vec![reading.level(b.level).power(b.power.unwrap_or(unknown)).trust(b.trust)]
}

fn ask(port: &mut dyn Port, p: &Product) -> Option<Battery> {
    match p.family {
        Airoha => airoha(port),
        TurtleBeach => turtle_beach(port),
        AlienHeadset => alien_headset(port),
        AlienMouse { level, charger, from } => alien_mouse(port, level, charger, from),
        AlienKeyboard => alien_keyboard(port),
        Inzone => match inzone(port)?[..] {
            [charger, level, ..] => exact(level, charging(charger != 0)),
            _ => None,
        },
        InzoneBuds => match inzone(port)?[..] {
            // Left, right and case. FF is an earbud that is in the case.
            [_, left, _, right, ..] => exact(left.min(right), None),
            _ => None,
        },
        InzoneMouse => inzone_mouse(port),
        PlayStationLink => playstation_link(port),
        OldQuantum => old_quantum(port),
        Quantum => quantum(port),
        SynMaxAir => syn_max_air(port),
        KoneProAir => kone_pro_air(port),
        KoneXpAir => kone_xp_air(port, p.cable),
        Epos => epos(port, if p.cable { 1 } else { 5 }),
        Jabra { to, .. } => jabra(port, to),
        Blk(zero) => blk(port, zero),
        MchoseMc => mchose_mc(port),
        MsiMouse => msi_mouse(port),
        MsiPro => msi_pro(port),
        LenovoVoip => lenovo_voip(port),
        LegionM410 => legion_m410(port, p.cable),
        Moondrop => moondrop(port),
        Fractal => fractal(port),
        Hecate => hecate(port, if p.cable { 0xe0 } else { 0xd0 }),
    }
}

/// The chips of Airoha never send their answer: report 07 has to be fetched, and each time it
/// brings one piece. Its second byte tells how much of it is new. The rest is left over from
/// older answers, and it often looks like a good one.
fn pieces<T>(port: &mut dyn Port, question: &[u8], parse: fn(&[u8]) -> Option<T>) -> Option<T> {
    // Take out what was waiting. Some receivers repeat their last piece until they have another.
    let mut last = None;
    for _ in 0..16 {
        let piece = port.get_input(0x07).filter(|r| r.get(1).is_some_and(|new| *new > 0));
        let no_more = piece.is_none() || piece == last;
        last = piece;
        if no_more {
            break;
        }
    }
    if !port.write(question) {
        return None;
    }
    let mut text = Vec::new();
    (0..20).find_map(|_| {
        port.pause(ms(25));
        let piece = port.get_input(0x07).filter(|r| last.as_ref() != Some(r))?;
        let [0x07, new, _, data @ ..] = &piece[..] else { return None };
        text.extend_from_slice(data.get(..*new as usize).unwrap_or(data));
        parse(&text)
    })
}

/// "Battery of the headset", in the language of the chip. A receiver stopped working until it was
/// plugged in again when the lengths in here were wrong.
const RACE_BATTERY: [u8; 10] = [0x06, 0x07, 0x80, 0x05, 0x5a, 0x03, 0x00, 0xd6, 0x0c, 0x00];

fn airoha(port: &mut dyn Port) -> Option<Battery> {
    let newest = |text: &[u8]| {
        text.windows(9).rev().find_map(|w| match *w {
            // Zero is what a headset says while it is starting.
            [0x05, 0x5d, 0x05, 0x00, 0xd6, 0x0c, 0x00, _, level @ 1..=100] => Some(level),
            _ => None,
        })
    };
    // The program of the brand asks the same receiver and may have taken the answer.
    let level = (0..2).find_map(|_| pieces(port, &RACE_BATTERY, newest))?;
    exact(level, None)
}

/// Comes back with the answer, so that it is not taken for the answer to Swarm II.
const TICKET: &[u8; 8] = b"AnyBatt!";

/// Newer headsets of Turtle Beach have a small web server inside (CoAP), and "GSI" is the page
/// with the battery. Before asking a Stealth 700, Swarm II sends the command 99 42, which enables
/// something in the receiver. Another project got the page without it, so it is not sent here.
/// <https://github.com/lykosapps/Neap/blob/main/FINDINGS.md>
fn turtle_beach(port: &mut dyn Port) -> Option<Battery> {
    // First the plain question. The second is the one of Swarm II, which also asks to be told
    // about the changes: not all the models are known to answer the first.
    let ways: [&[u8]; 2] = [b"\xb3GSI", b"\x61\x00\x53GSI"];
    let (level, power) = (1..).zip(ways).find_map(|(number, path)| pieces(port, &get_page(number, path), page))?;
    exact(level, power)
}

fn get_page(number: u8, path: &[u8]) -> Vec<u8> {
    let message = [&[0x02, 0x99, 0x48, 0x01, 0x42, number], &TICKET[..], path].concat();
    let length = message.len() as u8;
    [&[0x06, length + 4, 0x00, 0x05, 0x5a, length, 0x00], &message[..]].concat()
}

/// `{"OR":"GSI","KVP":{.. "230":"1","240":"71","250":"0", ..}}`: 240 is the level, and 250 is 1 while
/// it charges. The Stealth 700 leaves 250 always at 0, so a 0 does not say much.
fn page(text: &[u8]) -> Option<(u8, Option<Power>)> {
    let start = text.windows(TICKET.len()).rposition(|w| w == TICKET)?;
    let text = String::from_utf8_lossy(text.get(start..)?);
    let (_, rest) = text.split_once(r#"","240":""#)?;
    let (level, rest) = rest.split_once(r#"","250":""#)?;
    let level = level.parse().ok().filter(|l| (1..=100).contains(l))?;
    Some((level, (rest.chars().next()? == '1').then_some(Power::Charging)))
}

/// The same chip, but Alienware put its own questions in it.
/// <https://github.com/romain-ncls/awpro/blob/main/src/protocol.rs>
fn alien_headset(port: &mut dyn Port) -> Option<Battery> {
    let answer = |r: &[u8]| match *r {
        [0x07, 0xc0, 0x0a, length @ 9..=10, _, _, level, state, critical, _, _, low, ..] => {
            // The last byte is chosen so that the xor of all of them is zero.
            let xor = r.get(3..usize::from(length) + 5)?.iter().fold(0, |x, b| x ^ b);
            let level = if critical == 1 { low } else { level };
            (xor == 0 && level > 0).then_some((level, state == 1))
        }
        _ => None, // 07 00 80 is "wait"
    };
    // One question in a hundred is lost.
    let (level, cable) = (0..2).find_map(|_| {
        port.set_output(&[0x06, 0xc0, 0x0a]).then_some(())?;
        (0..15).find_map(|_| {
            port.pause(ms(20));
            answer(&port.get_input(0x07)?)
        })
    })?;
    exact(level, plugged(cable, level))
}

/// These mice have the level twice: in tens in byte 6 and exact in byte 11. Nobody has looked at
/// byte 11 in the AW720M. <https://github.com/gokceonur/aw620m-macos>
fn alien_mouse(port: &mut dyn Port, level: usize, charger: usize, from: u8) -> Option<Battery> {
    let answer = |r: &[u8]| match *r {
        [_, 0xc0, 0x0a, 4..=255, ..] => {
            let level = r.get(level).copied().filter(|l| (1..=100).contains(l))?;
            Some((level, *r.get(charger)? >= from))
        }
        _ => None, // with a 3 the mouse sleeps, or it is just waking up
    };
    let (percent, plugged) = (0..2).find_map(|_| hid::ask(port, &[0x00, 0xc0, 0x0a], ms(400), answer))?;
    battery(percent, charging(plugged), if level == 6 { Trust::Steps } else { Trust::Exact })
}

fn alien_keyboard(port: &mut dyn Port) -> Option<Battery> {
    port.flush();
    port.set_feature(&[0x00, 0x0e, 0xa1]).then_some(())?;
    let (level, state) = hid::wait_for(port, ms(800), &mut |r| match *r {
        [_, 0x0e, 0xa1, level @ 1..=100, state, ..] => Some((level, state)),
        _ => None,
    })?;
    exact(level, charging(state == 4))
}

/// Sony INZONE. The two bytes before the last are ours to choose and come back in the answer. The
/// last one is a sum, also in the answer. Gives what the answer has between them.
fn inzone(port: &mut dyn Port) -> Option<Vec<u8>> {
    const QUESTION: [u8; 14] = [0x02, 0x0c, 0x01, 0x00, 0xfc, 0x08, 0x96, 0xc3, 0x41, 0x04, 0x01, 0x02, 0x01, 0xa2];
    let answer = |r: &[u8]| {
        let end = *r.get(1)? as usize + 1;
        let sum = r.get(5..end)?.iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
        match *r {
            [0x02, _, 0x04, 0xff, _, 0x00, 0x96, 0xc3, to, 0x04, 0x10 | 0xa0, 0x02, 0x01, ..]
                if to >> 4 == 1 && r.get(end) == Some(&sum) =>
            {
                r.get(13..end).map(<[u8]>::to_vec)
            }
            _ => None,
        }
    };
    (0..2).find_map(|_| hid::ask(port, &QUESTION, ms(450), answer))
}

/// It only knows four steps: low, moderate, good and high.
/// <https://github.com/HAK5t0n/inzone-mac/blob/main/docs/PROTOCOL.md>
fn inzone_mouse(port: &mut dyn Port) -> Option<Battery> {
    let mut ask = |what: u8, on_its_own: u8, wait| {
        hid::ask(port, &[0x00, 0xa0, what], ms(wait), |r| match *r {
            [_, 0xa0, w, _, 1..=255, value, ..] if w == what => Some(value),
            [_, 0x99, w, _, 1..=255, value, ..] if w == on_its_own => Some(value),
            _ => None,
        })
    };
    let step = ask(0x04, 0x03, 600)?;
    let level = *[15, 40, 65, 90].get(step as usize)?;
    battery(level, charging(ask(0x09, 0x02, 300) == Some(1)), Trust::Steps)
}

/// The adapter answers for the headset that is linked to it, in feature reports. Both have
/// fifteen steps. <https://github.com/Jprnp/pslink-libusb>
fn playstation_link(port: &mut dyn Port) -> Option<Battery> {
    let mut get = |id: u8| port.get_feature(id).filter(|r| r.first() == Some(&id));
    let link = get(0x82)?;
    if link.get(1) != Some(&1) {
        return None;
    }
    let name = get(0xa0)?;
    let steps = if name.get(1..)?.starts_with(b"PULSE Explore") {
        // One earbud in each half of the byte, and nothing for the one that is in the case.
        let both = *get(0xb0)?.get(55)?;
        [both & 0x0f, both >> 4].into_iter().filter(|steps| *steps > 0).min()?
    } else if name.get(1..)?.starts_with(b"PULSE Elite") {
        *link.get(3)?
    } else {
        return None;
    };
    exact(((u16::from(steps) * 100 + 7) / 15).min(255) as u8, None)
}

/// JBL up to the Quantum 910. A number that the receiver does not know is answered with the
/// report of another, so the first byte matters. The receiver keeps the last level of a headset
/// that is off, so it is asked for the link first.
/// <https://github.com/Tymon3310/jbl-quantum-linux/blob/main/docs/QUANTUM610_PACKETS.md>
fn old_quantum(port: &mut dyn Port) -> Option<Battery> {
    let mut get = |id: u8| match port.get_feature(id)?[..] {
        [i, value, ..] if i == id => Some(value),
        _ => None,
    };
    if get(0x68)? != 1 {
        return None;
    }
    exact(get(0x49).filter(|level| *level > 0)?, None)
}

/// JBL from the Quantum 520 on, with the same two questions in another form. The highest bit is
/// "yes" in the first and "charging" in the second.
/// <https://github.com/sidmax7/QuantumEngine/blob/main/quantum-linux/crates/jbl-quantum/src/envelope.rs>
fn quantum(port: &mut dyn Port) -> Option<Battery> {
    let mut get = |key: u8| {
        port.flush();
        port.set_feature(&[0x88, 0x00, 0xdd, 0x01, 0x00, 0x01, 0x00, 0x02, 0x00, key, 0x00]).then_some(())?;
        hid::wait_for(port, ms(400), &mut |r| match *r {
            [0x86, 0x00, 0xdd, 0x01, 0x00, 0x01, _, _, _, _, status, k, 0x00, 1..=255, 0x00, value, ..]
                if status < 0x80 && k == key =>
            {
                Some(value)
            }
            _ => None,
        })
    };
    if get(0x35).is_some_and(|link| link < 0x80) {
        return None;
    }
    let value = get(0x0d)?;
    if value & 0x7f == 0 { None } else { exact(value & 0x7f, charging(value >= 0x80)) }
}

/// Millivolts and percentage of the ROCCAT Syn Max Air, measured by its owner during 16 hours:
/// <https://github.com/ferloom/Wireless-Device-Battery-Monitor/blob/main/src/drivers/roccat.rs>
const SYN: &[(u16, u8)] = &[
    (4_080, 100),
    (4_040, 97),
    (4_000, 92),
    (3_960, 86),
    (3_920, 78),
    (3_880, 70),
    (3_840, 66),
    (3_800, 60),
    (3_780, 53),
    (3_760, 45),
    (3_740, 34),
    (3_720, 26),
    (3_700, 20),
    (3_680, 15),
    (3_660, 11),
    (3_640, 7),
    (3_600, 3),
    (3_500, 0),
];

fn from_curve(curve: &[(u16, u8)], millivolts: u16) -> u8 {
    if curve.first().is_some_and(|(full, _)| millivolts >= *full) {
        return 100;
    }
    let between = curve.windows(2).find_map(|pair| match *pair {
        [(high, more), (low, less)] if (low..high).contains(&millivolts) => {
            let part = f32::from(millivolts - low) / f32::from(high - low);
            Some(f32::from(less) + part * (f32::from(more) - f32::from(less)))
        }
        _ => None,
    });
    between.unwrap_or(0.0).round() as u8
}

fn syn_max_air(port: &mut dyn Port) -> Option<Battery> {
    let (millivolts, state) = hid::ask(port, &[0x00, 0x8a, 0x07, 0x06, 0x01], ms(900), |r| match *r {
        [_, 0x8a, 0x83, 0x06, _, _, _, low, high, _, _, state, ..] => Some((u16::from_le_bytes([low, high]), state)),
        _ => None, // E0 to E6 are its wheels and its microphone
    })?;
    match (millivolts, state) {
        (4_180.., 1) => exact(100, Some(Power::Full)),
        (3_000.., 0) => battery(from_curve(SYN, millivolts), charging(false), Trust::Voltage),
        _ => None, // the charger hides the voltage of the battery
    }
}

/// <https://github.com/Bl4ckspell7/konectl/blob/main/docs/protocol.md>
fn kone_pro_air(port: &mut dyn Port) -> Option<Battery> {
    let answer = |r: &[u8]| match *r {
        [_, 0x90, 0x0a, 0x04, _, plugged, tens, charging, _, _, _, level, ..] => Some(Some((plugged, tens, charging, level))),
        [_, 0x90, 0x0a, 0x03, ..] => Some(None), // it sleeps
        _ => None,
    };
    let (plugged, tens, state, level) = hid::ask(port, &[0x00, 0x90, 0x0a], ms(600), answer)??;
    let power = match (state, plugged, tens) {
        (1, ..) => Power::Charging,
        (_, 1, 100) => Power::Full,
        _ => Power::OnBattery,
    };
    match level {
        1..=100 => exact(level, Some(power)),
        _ => battery(tens, Some(power), Trust::Steps).filter(|b| b.level > 0),
    }
}

/// Feature report 06: for whom, what, 07 for "read". The answer has 08 after them when it is
/// ready, and then how much of it is new. The receiver passes nothing to the mouse until it has
/// been asked about the link in two steps, which is also how it is known that the mouse is there.
/// <https://github.com/cakebomb999/konexp/blob/main/docs/PROTOCOL-XP-AIR.md>
fn kone_xp_air(port: &mut dyn Port, cable: bool) -> Option<Battery> {
    let mut ask = |to: u8, what: u8, how: u8, needed: u8| {
        (0..2).find_map(|_| {
            port.set_feature(&[0x06, to, what, how, 0x00]).then_some(())?;
            port.pause(ms(60));
            (0..4).find_map(|_| {
                port.pause(ms(30));
                port.get_feature(0x06).filter(|r| match r[..] {
                    [0x06, t, w, 0x08, new, ..] => (t, w) == (to, what) && new >= needed,
                    _ => false,
                })
            })
        })
    };
    if !cable {
        ask(0, 0x00, 0x04, 0)?;
        if ask(0, 0x00, 0x05, 9)?.get(13) != Some(&1) {
            return None;
        }
    }
    match ask(u8::from(!cable), 0x44, 0x07, 3)?[..] {
        // 0 is on the cable or in its dock.
        [_, _, _, _, _, _, 0, 100, ..] => battery(100, Some(Power::Full), Trust::Steps),
        [_, _, _, _, _, _, radio @ 0..=1, level, ..] => battery(level, charging(radio == 0), Trust::Steps),
        _ => None,
    }
}

/// EPOS. Twelve bytes in front of the message, with its length and its CRC-8.
fn epos(port: &mut dyn Port, to: u8) -> Option<Battery> {
    let question = [0x01, 0xeb, 0xfe, 0x01, 0x00, 0x04, 0x00, to, 0x00, 0x04, 0x00, 0xa5, 0x00, 0x12, 0x00, 0x03, 0x00];
    let level = hid::ask(port, &question, ms(800), |r| match *r {
        // Without the headset the question comes back from the receiver.
        [0x01, 0xeb, 0xfe, _, _, _, _, 0x01, 0x00, 0x04, 0x00, 0xa5, 0x00, ..] if to != 1 => Some(None),
        [0x01, 0xeb, 0xfe, _, _, _, _, from, 0x00, 0x06, 0x00, check, 0x00, 0x12, 0x00, 0x03, 0x00, level, 0x00, ..]
            if from == to - 1 && check == crc8(r.get(13..19)?) =>
        {
            Some(Some(level))
        }
        _ => None,
    })??;
    battery(level, None, Trust::Steps)
}

fn crc8(data: &[u8]) -> u8 {
    data.iter().fold(0xff, |crc, byte| (0..8).fold(crc ^ byte, |c: u8, _| if c >= 0x80 { (c << 1) ^ 0x07 } else { c << 1 }))
}

/// Jabra. The 5A is ours and comes back. 46 is "read" and FE in the answer is "no".
/// <https://github.com/Watchdog0x/jabridge>
fn jabra(port: &mut dyn Port, to: u8) -> Option<Battery> {
    let (flags, level) = hid::ask(port, &[0x05, to, 0x00, 0x5a, 0x46, 0x12, 0x02], ms(700), |r| match *r {
        [0x05, 0x00, from, 0x5a, 0xc8..=0xff, 0x12, 0x02, flags, level, ..] if from == to => Some(Some((flags, level))),
        [0x05, 0x00, from, 0x5a, 0xc0..=0xff, 0xfe, ..] if from == to => Some(None),
        _ => None,
    })??;
    exact(level, charging(flags & 1 == 1))
}

/// "BLK", in the headsets with a chip of C-Media and others that copied it: MCHOSE, ATK, Fifine...
fn blk(port: &mut dyn Port, zero: Option<Power>) -> Option<Battery> {
    let answer = |r: &[u8]| match *r {
        [0x55, 0x0a, ..] | [0x55, 0x65, _, 0x1a, ..] => Some(None), // the headset is off
        [0x55, 0x65, level, state, ..] => {
            let power = match state {
                2 => Power::OnBattery,
                3 => Power::Charging,
                4 => return Some(exact(if level == 0 { 100 } else { level.min(100) }, Some(Power::Full))),
                // With a 1 it can be the question, that some receivers send back.
                0 if level > 1 => plugged(zero? == Power::Charging, level)?,
                _ => return None,
            };
            (1..=100).contains(&level).then_some(exact(level, Some(power)))
        }
        _ => None,
    };
    (0..2).find_map(|_| hid::ask(port, &[0x55, 0x65, 0x01], ms(450), answer))?
}

/// Another protocol of MCHOSE, with the charger in the highest bit of the level.
fn mchose_mc(port: &mut dyn Port) -> Option<Battery> {
    let value = hid::ask(port, &[0x55, 0xaa, 0x01, 0x00, 0x01, 0x00, 0x01, 0x0b], ms(700), |r| match *r {
        [0x55, 0xaa, 0x01, _, 3..=255, 0x00, 0x01, 0x0b, there, value, ..] => Some((there != 0).then_some(value)),
        _ => None,
    })??;
    exact(value & 0x7f, charging(value >= 0x80))
}

/// MSI Center also sends 41 80 before, which puts the mouse in the hands of the program. It is
/// not needed.
fn msi_mouse(port: &mut dyn Port) -> Option<Battery> {
    let value = hid::ask(port, &[0x00, 0x0f, 0x20], ms(700), |r| match *r {
        [_, 0x0f, 0x20, ..] => r.get(15).copied(),
        _ => None,
    })?;
    if value == 0 { None } else { exact(value & 0x7f, charging(value >= 0x80)) }
}

fn msi_pro(port: &mut dyn Port) -> Option<Battery> {
    let (level, supply) = hid::ask(port, &[0x00, 0x0d, 0xb0, 0x01, 0x00, 0x00, 0x00, 0x05], ms(700), |r| match *r {
        [_, _, _, _, _, _, _, 0x05, _, level @ 1..=100, supply @ 1..=2, ..] => Some((level, supply)),
        _ => None,
    })?;
    exact(level, plugged(supply == 1, level))
}

fn lenovo_voip(port: &mut dyn Port) -> Option<Battery> {
    port.flush();
    port.set_feature(&[0x24, 0x01]).then_some(())?;
    let level = hid::wait_for(port, ms(700), &mut |r| match *r {
        [0x27, 0x01, error, _, _, _, _, level, ..] => Some((error == 0 && level > 0).then_some(level)),
        _ => None,
    })??;
    exact(level, None)
}

/// Bytes 1 and 2 are the sum of the others.
fn legion_m410(port: &mut dyn Port, cable: bool) -> Option<Battery> {
    let link = if cable { 0x38 } else { 0x18 };
    let (state, level, plugged) = hid::ask(port, &[0x04, 0x1a + link, 0x00, 0x1a, link], ms(600), |r| match *r {
        [0x04, _, _, 0x1a, l, 0x00, 0x00, state, level, plugged, ..] if l == link && (state, level) != (0, 0) => {
            Some((state, level, plugged))
        }
        _ => None,
    })?;
    if state >= 0xfe { None } else { exact(level, charging(plugged == 1)) }
}

/// The only one here that answers where the volume keys are, so Windows takes it for somebody
/// using the computer. One question is enough: without the headset nobody answers.
fn moondrop(port: &mut dyn Port) -> Option<Battery> {
    let level = hid::ask(port, &[0x4b, 0x80, 0x27, 0x00], ms(500), |r| match *r {
        [0x4b, 0x80, 0x27, 6..=255, _, _, _, _, 1..=255, level, ..] => Some(level),
        _ => None,
    })?;
    exact(level, None)
}

/// <https://github.com/charlietran/scapectl>
fn fractal(port: &mut dyn Port) -> Option<Battery> {
    let (level, cable) = hid::ask(port, &[0x02, 0xf1, 0x21], ms(700), |r| match *r {
        [0x02, 0xf1, 0x21, 0x00, ..] => Some((*r.get(15)?, *r.get(23)? == 1)),
        _ => None,
    })?;
    if level == 0 { None } else { exact(level, plugged(cable, level)) }
}

fn hecate(port: &mut dyn Port, id: u8) -> Option<Battery> {
    let (level, state) = hid::ask(port, &[id, 0x35, 0xbb, 0x01], ms(700), |r| match *r {
        [i, 0x35, 0xbb, 7..=255, 0x00, 0x01, level @ 1..=100, state, ..] if i == id => Some((level, state)),
        _ => None,
    })?;
    exact(level, charging(state != 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{fake, fake::Step, fake::Step::*};

    /// A collection that this family accepts.
    fn channel(family: Family) -> Caps {
        let (page, usage, input, output, feature) = match family {
            Airoha | TurtleBeach | AlienHeadset => (0xff13, 1, 62, 62, 0),
            AlienMouse { .. } | SynMaxAir | KoneProAir | MsiMouse => (0xff00, 1, 65, 65, 0),
            AlienKeyboard => (0xff00, 1, 65, 0, 65),
            Inzone | InzoneBuds => (0xff04, 1, 64, 64, 0),
            InzoneMouse => (0xff90, 0xff00, 65, 65, 0),
            PlayStationLink => (0xff01, 0x20, 0, 0, 64),
            OldQuantum => (0xff13, 1, 2, 62, 64),
            Quantum => (0xff12, 1, 64, 64, 64),
            KoneXpAir => (0xff03, 0xff00, 8, 0, 30),
            Epos => (0xffff, 1, 107, 107, 0),
            Jabra { usage, .. } => (0xff00, usage, 64, 64, 0),
            Blk(_) => (0xff90, 1, 64, 64, 0),
            MchoseMc => (0xff07, 0x0222, 64, 64, 0),
            MsiPro => (0x00ff, 1, 65, 65, 0),
            LenovoVoip => (0xff07, 0x0222, 61, 0, 61),
            LegionM410 => (0xff1c, 0x0092, 64, 64, 0),
            Moondrop => (0x000c, 1, 64, 64, 0),
            Fractal => (0xff00, 1, 64, 64, 0),
            Hecate => (0xff02, 2, 64, 64, 0),
        };
        Caps { page, usage, input, output, feature }
    }

    fn device(vendor: u16, product: u16, steps: &[Step]) -> HidDevice {
        let known = PRODUCTS.iter().find(|p| (p.vendor, p.product) == (vendor, product)).unwrap();
        let mut device = fake::device(vendor, product, channel(known.family), steps);
        device.label = known.label.unwrap_or("Something").into();
        assert!((DRIVER.supports)(&device), "{product:04x} is not supported");
        device
    }

    /// Reads a device that must be asked exactly what the script says.
    fn talk(vendor: u16, product: u16, steps: &[Step]) -> Reading {
        let device = device(vendor, product, steps);
        let reading = read(&device).remove(0);
        assert_eq!(device.fake.as_ref().unwrap().left(), 0, "the conversation was not finished");
        reading
    }

    fn shown(reading: &Reading) -> (Option<u8>, Power) {
        (reading.level, reading.power)
    }

    /// Bytes as they are written in the notes of everybody.
    fn hex(text: &str) -> Vec<u8> {
        text.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    fn say(text: &str) -> Step {
        Input(hex(text))
    }

    fn asked(text: &str) -> Step {
        Write(hex(text))
    }

    const NOTHING_NEW: &str = "07 00 80 05 5B 03 00 D6 0C 00 05 5D 05 00 D6 0C 00 00 4B";

    fn race() -> Step {
        asked("06 07 80 05 5A 03 00 D6 0C 00")
    }

    /// Captures of a Maxwell, with an older answer (69 %) after the new one (68 %).
    #[test]
    fn audeze_only_the_new_bytes_count() {
        let answer = "07 10 80 05 5B 03 00 D6 0C 00 05 5D 05 00 D6 0C 00 00 44 01 4A AE 2B D3 44 C7 80 01 05 5C 03 00 80 2C \
                      03 05 5B 03 00 D6 0C 00 05 5D 05 00 D6 0C 00 00 45";
        let old = say("07 10 80 05 5B 03 00 D6 0C 00 05 5D 05 00 D6 0C 00 00 4B");
        let reading = talk(0x3329, 0x4b19, &[old, say(NOTHING_NEW), race(), say(NOTHING_NEW), say(answer)]);
        assert_eq!((shown(&reading), reading.trust), ((Some(68), Power::OnBattery), Trust::Exact));
        let answer = "07 25 00 05 5C 03 00 80 2C 03 05 5C 03 00 80 2C 01 05 5C 03 00 80 2C 00 05 5B 03 00 D6 0C 00 05 5D 05 \
                      00 D6 0C 00 00 4D 2C 1C 05 5B 03 00 D6 0C 00 05 5D 05 00 D6 0C 00 00 4B 00 D6 0C";
        assert_eq!(talk(0x3329, 0x4b18, &[race(), say(answer)]).level, Some(77));
    }

    #[test]
    fn audeze_an_answer_may_come_in_parts() {
        let ack = say("07 07 80 05 5B 03 00 D6 0C 00");
        assert_eq!(talk(0x3329, 0x4b29, &[race(), ack.clone(), say("07 09 80 05 5D 05 00 D6 0C 00 00 33")]).level, Some(51));
        let halves = [race(), ack.clone(), say("07 04 80 05 5D 05 00"), say(NOTHING_NEW), say("07 05 80 D6 0C 00 00 33")];
        assert_eq!(talk(0x3329, 0x4b29, &halves).level, Some(51));
        // Its own program took the answer: ask again. And 0 % is not a level yet.
        let zero = say("07 09 80 05 5D 05 00 D6 0C 00 00 00");
        assert_eq!(
            talk(0x34f0, 0x3210, &[race(), ack.clone(), Silence, race(), zero, say("07 09 80 05 5D 05 00 D6 0C 00 00 46")]).level,
            Some(70)
        );
        assert_eq!(talk(0x34f0, 0x3210, &[race(), ack, Silence, race(), Silence]).level, None);
    }

    #[test]
    fn audeze_on_its_cable() {
        let reading =
            talk(0x3329, 0x4b1e, &[race(), say("07 10 00 05 5B 03 00 D6 0C 00 05 5D 05 00 D6 0C 00 00 45 0C 00 00 45")]);
        assert_eq!(shown(&reading), (Some(69), Power::Charging));
        assert_eq!((reading.id.as_str(), reading.wired), ("3329:4b18", true));
        assert_eq!(talk(0x3329, 0x4b1a, &[race(), say("07 09 00 05 5D 05 00 D6 0C 00 00 64")]).power, Power::Full);
    }

    /// Seen in an Atlas Air: the receiver gives its last piece again and again.
    #[test]
    fn a_piece_from_before_is_not_an_answer() {
        let old = say("07 09 80 05 5D 05 00 D6 0C 00 00 21");
        let steps = |new: Step| [vec![old.clone(); 2], vec![race(), old.clone(), old.clone(), new]].concat();
        assert_eq!(talk(0x10f5, 0x2280, &steps(say("07 09 80 05 5D 05 00 D6 0C 00 00 20"))).level, Some(32));
        let in_vain = [vec![old.clone(); 2], vec![race()], vec![old.clone(); 20]].concat();
        assert_eq!(talk(0x10f5, 0x2280, &[&in_vain[..], &in_vain].concat()).level, None);
    }

    /// The page of a Stealth 600X as its owner captured it, in pieces of 59 bytes.
    fn gsi(ticket: &[u8], level: &str, charging: &str) -> Vec<Step> {
        let json = format!(
            r#"{{"OR":"GSI","KVP":{{"200":"1","210":"0","220":"My Headset","230":"1","240":"{level}","250":"{charging}","260":"50","270":"0","280":"4","290":"1","2a0":"100","2b0":"86","2c0":"50"}}}}"#
        );
        let message = [&[0x02, 0x99, 0x68, 0x45, 0x42, 0x01], ticket, &[0xff], json.as_bytes()].concat();
        let all = [&[0x05, 0x5d, message.len() as u8, 0x00], &message[..]].concat();
        all.chunks(59).map(|part| Input([&[0x07, part.len() as u8, 0x00], part].concat())).collect()
    }

    const PLAIN: &str = "06 16 00 05 5A 12 00 02 99 48 01 42 01 41 6E 79 42 61 74 74 21 B3 47 53 49";
    const AS_SWARM: &str = "06 18 00 05 5A 14 00 02 99 48 01 42 02 41 6E 79 42 61 74 74 21 61 00 53 47 53 49";

    #[test]
    fn turtle_beach_questions_are_exact() {
        assert_eq!(get_page(1, b"\xb3GSI"), hex(PLAIN));
        assert_eq!(get_page(2, b"\x61\x00\x53GSI"), hex(AS_SWARM));
        assert_eq!(RACE_BATTERY[1] as usize, RACE_BATTERY.len() - 3);
    }

    #[test]
    fn turtle_beach() {
        let reading = talk(0x10f5, 0x2232, &[vec![asked(PLAIN)], gsi(TICKET, "71", "0")].concat()[..3]);
        assert_eq!((shown(&reading), reading.certain), ((Some(71), Power::OnBattery), true));
        // The question of Swarm II, after another program took a piece of the first answer.
        let mut lost = gsi(TICKET, "82", "1");
        lost.remove(1);
        let answer = gsi(TICKET, "82", "1")[..2].to_vec();
        let steps = [vec![asked(PLAIN)], lost, vec![asked(AS_SWARM)], vec![say("07 00 00")], answer].concat();
        assert_eq!(shown(&talk(0x10f5, 0x229b, &steps)), (Some(82), Power::Charging));
    }

    #[test]
    fn turtle_beach_pages_for_others_are_ignored() {
        let foreign = gsi(&[4, 0, 0, 0, 0, 0, 0, 0], "71", "0");
        let news = say("07 24 00 7B 22 55 50 22 3A 22 47 53 49 22 2C 22 4B 56 50 22 3A 7B 22 32 34 30 22 3A 22 35 30 22 7D 7D");
        let steps = [vec![asked(PLAIN)], foreign.clone(), vec![news, asked(AS_SWARM)], foreign].concat();
        assert_eq!(talk(0x10f5, 0x225e, &steps).level, None);
        for level in ["0", "255", "", "-1", "7x"] {
            let text: Vec<u8> = [&TICKET[..], format!(r#","230":"1","240":"{level}","250":"0"}}"#).as_bytes()].concat();
            assert!(page(&text).is_none(), "{level}");
        }
        // The Stealth 700 does not say that it charges, but on its cable it does.
        let reading = talk(0x10f5, 0x2253, &[vec![asked(PLAIN)], gsi(TICKET, "58", "0")].concat()[..3]);
        assert_eq!((shown(&reading), reading.certain, reading.id.as_str()), ((Some(58), Power::Charging), false, "10f5:2251"));
    }

    /// Captures of an AW920H at 95 %, and of three Alienware Pro.
    #[test]
    fn alienware_headsets() {
        let ask = || asked("06 C0 0A");
        let good = "07 C0 0A 09 00 01 5F 00 00 1C 10 5F 02 06";
        let reading = talk(0x413c, 0xa515, &[ask(), say("07 00 80"), say(good)]);
        assert_eq!(shown(&reading), (Some(95), Power::OnBattery));
        let wrong = say("07 C0 0A 09 00 01 5F 00 00 1C 10 5F 02 07");
        // When it is nearly empty the level is somewhere else.
        let critical = say("07 C0 0A 09 00 01 0A 01 01 1C 10 06 02 0A");
        assert_eq!(shown(&talk(0x413c, 0xa515, &[ask(), wrong, Silence, ask(), critical])), (Some(6), Power::Charging));
        assert_eq!(talk(0x413c, 0xa515, &[ask(), say("07 00 80"), ask(), say("07 00 80")]).level, None);
        for (product, answer, level, power) in [
            (0xa529, "07 C0 0A 0A 00 00 21 00 00 FC 0D 21 00 02 F9", 33, Power::OnBattery),
            (0xa529, "07 C0 0A 0A 00 00 21 01 00 FC 0D 21 00 02 F8", 33, Power::Charging),
            (0xa529, "07 C0 0A 0A 00 00 40 00 00 04 0F 40 00 02 03", 64, Power::OnBattery),
            (0xa528, "07 C0 0A 0A 00 00 64 01 00 36 10 64 00 02 2F", 100, Power::Full),
        ] {
            let reading = talk(0x413c, product, &[ask(), say("07 C0 09 01 00 CC"), say(answer)]);
            assert_eq!((shown(&reading), reading.id.as_str()), ((Some(level), power), "413c:a529"));
        }
    }

    /// Captures of an AW620M and of an AW610M; the owner of the AW720M only described the answer.
    #[test]
    fn alienware_mice() {
        let ask = || asked("00 C0 0A");
        let read = |product, answer| talk(if product < 0x4000 { 0x413c } else { 0x0461 }, product, &[ask(), say(answer)]);
        assert_eq!(shown(&read(0x302d, "00 C0 0A 09 00 00 46 00 00 E3 01 46 00 00")), (Some(70), Power::OnBattery));
        assert_eq!(shown(&read(0x302d, "00 C0 0A 09 00 00 4C 00 00 00 00 4C 01 00")), (Some(76), Power::Charging));
        assert_eq!(shown(&read(0x4ec0, "00 C0 0A 04 00 01 46 00 00 F1 02 42")), (Some(66), Power::OnBattery));
        assert_eq!(shown(&read(0x4e9d, "00 C0 0A 04 00 01 46 01 00 E2 02 43")), (Some(67), Power::Charging));
        assert_eq!(shown(&read(0x3029, "00 C0 0A 09 00 02 50")), (Some(80), Power::Charging));
        assert_eq!(read(0x3029, "00 C0 0A 09 00 01 50").trust, Trust::Steps);
        let asleep = say("00 C0 0A 03 00 EC FA 0D");
        assert_eq!(talk(0x413c, 0x302d, &[ask(), asleep.clone(), Silence, ask(), asleep, Silence]).level, None);
    }

    /// Capture of Alienware Command Center: 92 %.
    #[test]
    fn alienware_keyboard() {
        let ask = || SetFeature(hex("00 0E A1"));
        let steps = [ask(), say("00 0E 05 01"), say("00 0E A1 5C 00")];
        let reading = talk(0x413c, 0x211d, &steps);
        assert_eq!((shown(&reading), reading.kind), ((Some(92), Power::OnBattery), Kind::Keyboard));
        assert_eq!(shown(&talk(0x413c, 0x211d, &[ask(), say("00 0E A1 25 04")])), (Some(37), Power::Charging));
    }

    const INZONE: &str = "02 0C 01 00 FC 08 96 C3 41 04 01 02 01 A2";

    /// Capture of an H5 (50 %), after one of an H9 II that answers to another program.
    #[test]
    fn inzone_headsets() {
        let foreign = "02 0E 04 FF 0B 00 96 C3 14 04 10 2A 00 00 24 CF";
        let steps = [asked(INZONE), say(foreign), say("02 0E 04 FF 0B 00 96 C3 14 04 10 02 01 00 32 B6")];
        assert_eq!(shown(&talk(0x054c, 0x0ebf, &steps)), (Some(50), Power::OnBattery));
        let steps = [asked(INZONE), say("02 0E 04 FF 0B 00 96 C3 14 04 10 02 01 01 24 A9")];
        assert_eq!(shown(&talk(0x054c, 0x0fa8, &steps)), (Some(36), Power::Charging));
        let off = [asked(INZONE), say("02 0E 04 FF 0B 00 96 C3 14 04 10 02 01 00 FF 83")];
        assert_eq!(talk(0x054c, 0x0fa8, &off).level, None);
        let broken = || say("02 0E 04 FF 0B 00 96 C3 14 04 10 02 01 00 32 B7");
        assert_eq!(talk(0x054c, 0x0ebf, &[asked(INZONE), broken(), Silence, asked(INZONE), broken(), Silence]).level, None);
    }

    #[test]
    fn inzone_buds() {
        let read = |answer| talk(0x054c, 0x0ec2, &[asked(INZONE), say(answer)]).level;
        assert_eq!(read("02 12 04 FF 0F 00 96 C3 14 04 10 02 01 00 50 00 46 00 5A 74"), Some(70)); // the lower one
        assert_eq!(read("02 12 04 FF 0F 00 96 C3 14 04 10 02 01 00 FF 00 46 00 5A 23"), Some(70)); // the left one is in the case
        assert_eq!(read("02 12 04 FF 0F 00 96 C3 14 04 10 02 01 00 FF 00 FF 00 5A DC"), None);
    }

    #[test]
    fn inzone_mouse() {
        let steps =
            [asked("00 A0 04"), say("00 99 01 00 01 01"), say("00 A0 04 00 01 03"), asked("00 A0 09"), say("00 A0 09 00 01 01")];
        let reading = talk(0x054c, 0x0fae, &steps);
        assert_eq!(
            (shown(&reading), reading.trust, reading.id.as_str()),
            ((Some(90), Power::Charging), Trust::Steps, "054c:0faf")
        );
        let refused = [asked("00 A0 04"), say("00 A0 04 00 03 EC FA 04")];
        assert_eq!(talk(0x054c, 0x0faf, &refused).level, None);
    }

    /// Checked against Sony's program: AE was 93 % left and 67 % right.
    #[test]
    fn playstation_link() {
        let name = |text: &str| Feature([&[0xa0], text.as_bytes()].concat());
        let mut status = vec![0u8; 64];
        (status[0], status[55]) = (0xb0, 0xae);
        let link = Feature(hex("82 01"));
        let mut one_in_the_case = status.clone();
        one_in_the_case[55] = 0x0e;
        let steps = [link.clone(), name("PULSE Explore"), Feature(one_in_the_case)];
        assert_eq!(talk(0x054c, 0x0ecc, &steps).level, Some(93));
        assert_eq!(talk(0x054c, 0x0ecc, &[link.clone(), name("PULSE Explore"), Feature(status)]).level, Some(67));
        assert_eq!(talk(0x054c, 0x0ecc, &[Feature(hex("82 01 00 0F")), name("PULSE Elite")]).level, Some(100));
        assert_eq!(talk(0x054c, 0x0ecc, &[link, name("Something new")]).level, None);
        assert_eq!(talk(0x054c, 0x0ecc, &[Feature(hex("82 00 00 0F"))]).level, None);
    }

    /// Captures of a Quantum 610 (90 %), and of a receiver that answers with the report before.
    #[test]
    fn old_quantum() {
        let read = |steps: &[&str]| talk(0x0ecb, 0x205c, &steps.iter().map(|s| Feature(hex(s))).collect::<Vec<_>>()).level;
        assert_eq!(read(&["68 01", "49 5A"]), Some(90));
        assert_eq!(read(&["68 00"]), None);
        assert_eq!(read(&["67 01"]), None);
        assert_eq!(read(&["68 01", "48 5A"]), None);
        assert_eq!(read(&["68 01", "49 FF"]), None);
        assert_eq!(read(&["68 01", "49 00"]), None);
    }

    /// Captures of a Quantum 650: 57 %, and 100 % while charging.
    #[test]
    fn quantum() {
        let link = || SetFeature(hex("88 00 DD 01 00 01 00 02 00 35 00"));
        let level = || SetFeature(hex("88 00 DD 01 00 01 00 02 00 0D 00"));
        let on = || say("86 00 DD 01 00 01 00 07 00 00 00 35 00 01 00 80");
        let volume = say("86 00 DD 03 00 01 00 07 00 00 00 0D 00 01 00 20"); // sent on its own
        let steps = [link(), on(), level(), volume, say("86 00 DD 01 00 01 00 07 00 00 00 0D 00 01 00 39")];
        assert_eq!(shown(&talk(0x0ecb, 0x2125, &steps)), (Some(57), Power::OnBattery));
        let steps = [link(), on(), level(), say("86 00 DD 01 00 01 00 07 00 00 00 0D 00 01 00 E4")];
        assert_eq!(shown(&talk(0x0ecb, 0x2126, &steps)), (Some(100), Power::Charging));
        assert_eq!(talk(0x0ecb, 0x2127, &[link(), say("86 00 DD 01 00 01 00 07 00 00 00 35 00 01 00 7F")]).level, None);
        // It refuses, and it does not know the question about the link.
        let refused = say("86 00 DD 01 00 01 00 07 00 00 80 0D 00 01 00 39");
        assert_eq!(talk(0x0ecb, 0x218d, &[link(), Silence, level(), refused, Silence]).level, None);
    }

    /// Captures of a Syn Max Air: 3.920 V, and 3.940 V in its dock.
    #[test]
    fn syn_max_air() {
        let ask = || asked("00 8A 07 06 01");
        let wheel = || say("00 E2 06 03 00 01 00 81 BF 20 3C");
        let reading = talk(0x1e7d, 0x3a3f, &[ask(), wheel(), say("00 8A 83 06 02 05 00 50 0F 50 0F 00")]);
        assert_eq!((shown(&reading), reading.trust), ((Some(78), Power::OnBattery), Trust::Voltage));
        assert_eq!(talk(0x1e7d, 0x3a3f, &[ask(), say("00 8A 83 06 02 05 00 64 0F 64 0F 01")]).level, None);
        assert_eq!(shown(&talk(0x1e7d, 0x3a3f, &[ask(), say("00 8A 83 06 02 05 00 60 10 60 10 01")])), (Some(100), Power::Full));
        assert_eq!(
            (from_curve(SYN, 0), from_curve(SYN, 3_740), from_curve(SYN, 3_730), from_curve(SYN, 9_999)),
            (0, 34, 30, 100)
        );
    }

    /// The answers in the notes of konectl.
    #[test]
    fn kone_pro_air() {
        let read = |product, answer: &str| talk(0x1e7d, product, &[asked("00 90 0A"), say(&format!("00 {answer}"))]);
        for (product, answer, level, power) in [
            (0x2c8e, "90 0A 04 00 00 32 00 00 E4 0A 36", 54, Power::OnBattery),
            (0x2c8e, "90 0A 04 00 00 32 00 00 E5 0A 32", 50, Power::OnBattery),
            (0x2c92, "90 0A 04 00 01 32 01 00 32 0B 32", 50, Power::Charging),
            (0x2c92, "90 0A 04 00 01 5A 01 00 FB 0B 5A", 90, Power::Charging),
            (0x2c92, "90 0A 04 00 01 64 00 00 F3 0B 64", 100, Power::Full),
        ] {
            let reading = read(product, answer);
            assert_eq!((shown(&reading), reading.trust, reading.id.as_str()), ((Some(level), power), Trust::Exact, "1e7d:2c8e"));
        }
        assert_eq!(read(0x2c8e, "90 0A 03 00 EC FA 0D").level, None);
        let rounded = read(0x2c8e, "90 0A 04 00 00 1E 00 00 A0 0A FF");
        assert_eq!((rounded.level, rounded.trust), (Some(30), Trust::Steps));
    }

    /// What the owner of a Kone XP Air got: 60 %, charging in its dock.
    #[test]
    fn kone_xp_air() {
        let ask = |text: &str| SetFeature(hex(text));
        let get = |text: &str| Feature(hex(text));
        let first = [ask("06 00 00 04 00"), get("06 00 00 08 00"), ask("06 00 00 05 00")];
        let there = get("06 00 00 08 09 01 02 03 04 05 06 07 08 01");
        let level = [ask("06 01 44 07 00"), get("06 01 44 00"), get("06 01 44 08 11 01 00 3C")];
        let reading = talk(0x1e7d, 0x2cb6, &[&first[..], std::slice::from_ref(&there), &level].concat());
        assert_eq!((shown(&reading), reading.trust, reading.kind), ((Some(60), Power::Charging), Trust::Steps, Kind::Mouse));
        // Without the mouse, the receiver is not asked for more. What follows the nine bytes is old.
        let gone = get("06 00 00 08 09 01 02 03 04 05 06 07 08 00 01");
        assert_eq!(talk(0x1e7d, 0x2cb6, &[&first[..], &[gone]].concat()).level, None);
        // The one of Turtle Beach gives the answer before this one for a while.
        let late = [ask("06 01 44 07 00"), there.clone(), there.clone(), get("06 01 44 08 11 01 01 46")];
        let reading = talk(0x10f5, 0x5017, &[&first[..], &[get("06 00 00 08 00"), there], &late].concat());
        assert_eq!(shown(&reading), (Some(70), Power::OnBattery));
        let cable = [ask("06 00 44 07 00"), get("06 00 44 08 11 01 00 3C")];
        assert_eq!(shown(&talk(0x1e7d, 0x2cb2, &cable)), (Some(60), Power::Charging));
    }

    /// Capture of an H3PRO on its cable (40 %).
    #[test]
    fn epos() {
        let cable = || asked("01 EB FE 01 00 04 00 01 00 04 00 A5 00 12 00 03 00");
        let reading =
            talk(0x1395, 0x0101, &[cable(), say("05 01"), say("01 EB FE 01 00 04 00 00 00 06 00 5F 00 12 00 03 00 28 00")]);
        assert_eq!((shown(&reading), reading.trust), ((Some(40), Power::Charging), Trust::Steps));
        assert_eq!(crc8(&hex("12 00 03 00")), 0xa5);
        assert_eq!(crc8(&hex("01 00 09 00")), 0x7a);
        let radio = || asked("01 EB FE 01 00 04 00 05 00 04 00 A5 00 12 00 03 00");
        let wrong = say("01 EB FE 01 00 04 00 04 00 06 00 5E 00 12 00 03 00 28 00");
        let right = say("01 EB FE 01 00 04 00 04 00 06 00 5F 00 12 00 03 00 28 00");
        assert_eq!(shown(&talk(0x1395, 0x0303, &[radio(), wrong, right])), (Some(40), Power::OnBattery));
        let off = say("01 EB FE 01 00 04 00 01 00 04 00 A5 00 12 00 03 00");
        assert_eq!(talk(0x1395, 0x0303, &[radio(), off]).level, None);
    }

    /// Capture of an Evolve2 65 behind a Link 380, after an answer to somebody else. The one on the
    /// cable is made up.
    #[test]
    fn jabra() {
        let ask = || asked("05 04 00 5A 46 12 02");
        let steps = [ask(), say("05 00 04 21 CA 12 02 01 09"), say("05 00 04 5A CA 12 02 04 15 0E 8F")];
        assert_eq!(shown(&talk(0x0b0e, 0x24c7, &steps)), (Some(21), Power::OnBattery));
        assert_eq!(talk(0x0b0e, 0x2e51, &[ask(), say("05 00 04 5A C6 FE F3")]).level, None);
        let reading = talk(0x0b0e, 0x2548, &[asked("05 08 00 5A 46 12 02"), say("05 00 08 5A C8 12 02 01 5F")]);
        assert_eq!((shown(&reading), reading.wired, reading.id.as_str()), ((Some(95), Power::Charging), true, "0b0e:2548"));
    }

    /// Captures of a Fifine HT6, two ATK N9 V2, a MCHOSE X9 and V9 PRO, an A7Pro and a K03S.
    #[test]
    fn blk() {
        let read = |vendor, product, answer| shown(&talk(vendor, product, &[asked("55 65 01"), say(answer)]));
        assert_eq!(read(0x3142, 0x00c3, "55 65 50 02 02 00 00 FF"), (Some(80), Power::OnBattery));
        assert_eq!(read(0x373b, 0x12d6, "55 65 5A 02 01 00 00 02"), (Some(90), Power::OnBattery));
        assert_eq!(read(0x373b, 0x1262, "55 65 64 03 01 00 00 02"), (Some(100), Power::Charging));
        assert_eq!(read(0x3837, 0x6045, "55 65 28 02"), (Some(40), Power::OnBattery));
        assert_eq!(read(0x3837, 0x600a, "55 65 00 04"), (Some(100), Power::Full));
        assert_eq!(read(0x291d, 0x385d, "55 65 28 00"), (Some(40), Power::OnBattery));
        assert_eq!(read(0x38a6, 0x0001, "55 65 50 00"), (Some(80), Power::Charging));
        assert_eq!(read(0x38a6, 0x0001, "55 65 64 00"), (Some(100), Power::Full));
        assert_eq!(read(0x36f9, 0xc001, "55 65 2D 02"), (Some(45), Power::OnBattery));
        assert_eq!(read(0x3142, 0x00c3, "55 0A").0, None);
        assert_eq!(read(0x3142, 0x00c3, "55 65 50 1A").0, None);
        // The question comes back, then something about the equaliser, then nothing.
        let noise = [asked("55 65 01"), say("55 65 01 00"), say("55 21 01 02"), Silence];
        assert_eq!(talk(0x38a6, 0x0001, &[&noise[..], &noise].concat()).level, None);
        // On its charger the K03S gives a number that nobody has checked.
        let charger = [asked("55 65 01"), say("55 65 34 00"), Silence];
        assert_eq!(talk(0x36f9, 0xc001, &[&charger[..], &charger].concat()).level, None);
    }

    #[test]
    fn some_numbers_are_shared_with_other_products() {
        for (vendor, product) in [(0x38a6, 0x0001), (0x36f9, 0xc001)] {
            let mut device = device(vendor, product, &[]);
            device.label = "AULA-A700".into();
            assert!(!(DRIVER.supports)(&device));
        }
    }

    #[test]
    fn mchose_mc() {
        let ask = || asked("55 AA 01 00 01 00 01 0B");
        let read = |answer| shown(&talk(0x3837, 0x6011, &[ask(), say("55 AA 01 00 03 00 04 22 01 10"), say(answer)]));
        assert_eq!(read("55 AA 01 00 03 00 01 0B 01 50"), (Some(80), Power::OnBattery));
        assert_eq!(read("55 AA 01 00 03 00 01 0B 01 D0"), (Some(80), Power::Charging));
        assert_eq!(read("55 AA 01 00 03 00 01 0B 00 50").0, None); // switched off
    }

    /// Capture of a GM31: 86 %, what MSI Center showed.
    #[test]
    fn msi() {
        let read = |answer| shown(&talk(0x0db0, 0x0d3c, &[asked("00 0F 20"), say("00 FF AA 00 00"), say(answer)]));
        assert_eq!(read("00 0F 20 00 00 23 05 7A 91 00 00 00 00 05 80 56 11"), (Some(86), Power::OnBattery));
        assert_eq!(read("00 0F 20 00 00 23 05 7A 91 00 00 00 00 05 80 D6 11"), (Some(86), Power::Charging));
        assert_eq!(read("00 0F 20 00 00 23 05 7A 91 00 00 00 00 05 80 00 11").0, None); // asleep
        let pro = |answer| talk(0x0db0, 0x1620, &[asked("00 0D B0 01 00 00 00 05"), say(answer)]);
        let reading = pro("00 0D B0 01 00 00 00 05 00 49 02");
        assert_eq!((shown(&reading), reading.kind), ((Some(73), Power::OnBattery), Kind::Keyboard));
        assert_eq!(shown(&pro("00 0D B0 01 00 00 00 05 00 49 01")), (Some(73), Power::Charging));
        assert_eq!(shown(&pro("00 0D B0 01 00 00 00 05 00 64 01")), (Some(100), Power::Full));
        assert_eq!(pro("00 0D B0 01 00 00 00 05 00 00 01").level, None);
    }

    /// Captures of a Legion M410 on its receiver (56 %) and on its cable (82 %).
    #[test]
    fn lenovo() {
        let steps = [asked("04 32 00 1A 18"), say("04 32 00 1A 18"), say("04 32 00 1A 18 00 00 00 38 00")];
        assert_eq!(shown(&talk(0x17ef, 0x6198, &steps)), (Some(56), Power::OnBattery));
        let steps = [asked("04 52 00 1A 38"), say("04 52 00 1A 38 00 00 00 52 01")];
        assert_eq!(shown(&talk(0x17ef, 0x6197, &steps)), (Some(82), Power::Charging));
        let asleep = [asked("04 32 00 1A 18"), say("04 32 00 1A 18 00 00 FE 38 00")];
        assert_eq!(talk(0x17ef, 0x6198, &asleep).level, None);
        let ask = || SetFeature(hex("24 01"));
        assert_eq!(talk(0x17ef, 0xa07d, &[ask(), say("27 04 00"), say("27 01 00 01 02 03 04 41")]).level, Some(65));
        assert_eq!(talk(0x17ef, 0xa07d, &[ask(), say("27 01 01 00 00 00 00 41")]).level, None); // not linked
    }

    #[test]
    fn moondrop_fractal_and_hecate() {
        let ask = || asked("4B 80 27 00");
        assert_eq!(talk(0x35d8, 0x0133, &[ask(), say("4B 80 28 01 01"), say("4B 80 27 06 00 00 00 00 01 32")]).level, Some(50));
        assert_eq!(talk(0x35d8, 0x0133, &[ask(), say("4B 80 27 06 00 00 00 00 00 32"), Silence]).level, None);
        let scape = |plugged: u8| {
            let mut answer = hex("02 F1 21 00");
            answer.resize(24, 0);
            (answer[15], answer[23]) = (73, plugged);
            shown(&talk(0x36bc, 0x0001, &[asked("02 F1 21"), say("02 11 21 00 01"), Input(answer)]))
        };
        assert_eq!((scape(0), scape(1)), ((Some(73), Power::OnBattery), (Some(73), Power::Charging)));
        let reading = talk(0x35bb, 0xa00b, &[asked("D0 35 BB 01"), say("D0 35 BB 0A 00 01 5A 00")]);
        assert_eq!(shown(&reading), (Some(90), Power::OnBattery));
        let reading = talk(0x35bb, 0xa211, &[asked("E0 35 BB 01"), say("E0 35 BB 07 00 01 5A 01")]);
        assert_eq!((shown(&reading), reading.id.as_str()), ((Some(90), Power::Charging), "35bb:a00b"));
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
        let good = [
            "07 10 80 05 5B 03 00 D6 0C 00 05 5D 05 00 D6 0C 00 00 44",
            "07 C0 0A 09 00 01 5F 00 00 1C 10 5F 02 06",
            "00 C0 0A 09 00 00 46 00 00 E3 01 46 00 00",
            "00 0E A1 5C 00",
            "02 0E 04 FF 0B 00 96 C3 14 04 10 02 01 00 32 B6",
            "00 A0 04 00 01 03",
            "82 01 00 0F",
            "68 01",
            "86 00 DD 01 00 01 00 07 00 00 00 0D 00 01 00 39",
            "00 8A 83 06 02 05 00 50 0F 50 0F 00",
            "00 90 0A 04 00 00 32 00 00 E4 0A 36",
            "06 01 44 08 11 01 00 3C",
            "01 EB FE 01 00 04 00 04 00 06 00 5F 00 12 00 03 00 28 00",
            "05 00 04 5A CA 12 02 00 57",
            "55 65 50 02",
            "55 AA 01 00 03 00 01 0B 01 50",
            "00 0F 20 00 00 23 05 7A 91 00 00 00 00 05 80 56",
            "00 0D B0 01 00 00 00 05 00 49 02",
            "27 01 00 01 02 03 04 41",
            "04 32 00 1A 18 00 00 00 38 00",
            "4B 80 27 06 00 00 00 00 01 32",
            "02 F1 21 00 00 00 00 00 00 00 00 00 00 00 00 49 00 00 00 00 00 00 00 01",
            "D0 35 BB 0A 00 01 5A 00",
        ];
        for product in PRODUCTS {
            for text in good {
                let whole = hex(text);
                for length in 0..=whole.len() {
                    for filler in [0x00, 0x7f, 0xff] {
                        let mut words = whole[..length].to_vec();
                        ask(&mut Parrot { words: words.clone(), left: 2 }, product);
                        words.resize(whole.len(), filler);
                        let found = ask(&mut Parrot { words, left: 2 }, product);
                        assert!(found.is_none_or(|b| b.level <= 100));
                    }
                }
            }
        }
    }

    #[test]
    fn the_table_is_sound() {
        for (i, p) in PRODUCTS.iter().enumerate() {
            let twin = PRODUCTS[..i].iter().any(|q| (q.vendor, q.product) == (p.vendor, p.product));
            assert!(!twin, "{:04x}:{:04x} is there twice", p.vendor, p.product);
            // A cable belongs to a receiver of the table with the same name and kind.
            let owner = PRODUCTS.iter().find(|q| (q.vendor, q.product) == (p.vendor, p.receiver)).unwrap();
            assert_eq!((owner.name, owner.kind), (p.name, p.kind));
            assert!(p.receiver == p.product || p.cable && !owner.cable, "{:04x}", p.product);
        }
    }

    #[test]
    fn only_through_the_right_channel_and_usb() {
        for p in PRODUCTS {
            let mut device = device(p.vendor, p.product, &[]);
            device.bus = Bus::Bluetooth;
            assert!(!(DRIVER.supports)(&device), "{:04x} over bluetooth", p.product);
            // The volume keys, the telephone and a mouse are never asked.
            for (page, usage) in [(0x000c, 1), (0x000b, 5), (0x0001, 2), (0x0001, 6)] {
                let keys = Caps { page, usage, input: 8, output: 3, feature: 65 };
                assert!(!(DRIVER.supports)(&fake::device(p.vendor, p.product, keys, &[])), "{:04x} at {page:04x}", p.product);
            }
        }
    }

    /// What Windows shows for real receivers, as their owners sent it to the projects above. The
    /// collection that takes the question goes first.
    const SEEN: &[(u16, u16, &str)] = &[
        (0x3329, 0x4b19, "FF13:0001 62/62/0, 000C:0001 2/0/0, 000B:0005 2/2/0"),
        (0x3329, 0x4b18, "FF13:0001 62/62/0, 000B:0005 2/2/0, 000C:0001 2/0/0"),
        (0x3329, 0x4b29, "FF13:0001 62/62/0, 000C:0001 2/0/0, 000B:0005 2/2/0"),
        (0x34f0, 0x5310, "FF13:0001 62/62/0, 000C:0001 2/0/0, 000B:0005 2/2/0"),
        (0x413c, 0xa529, "FF13:0001 62/62/0, 000C:0001 2/0/0, 000B:0005 2/2/0"),
        (0x0ecb, 0x20d9, "FF13:0001 62/62/0, 000C:0001 2/0/0, 000B:0005 2/2/0, FF13:0001 3/0/17"),
        (0x3738, 0x0072, "FF13:0001 62/62/0, 000B:0005 2/2/0, 000C:0001 32/32/0, 000C:0001 2/0/0"),
        (0x10f5, 0x229b, "FF13:0001 62/62/0, 000C:0001 2/0/0"),
        (0x10f5, 0x225e, "FF13:0001 62/62/0, 000C:0001 2/0/0"),
        (0x10f5, 0x2232, "FF13:0001 62/62/0, 000C:0001 2/0/0"),
        (0x10f5, 0x224c, "FF13:0001 62/62/0, 000C:0001 2/0/0"),
        (0x10f5, 0x224e, "FF13:0001 62/62/0, 000B:0005 2/2/0"),
        (0x10f5, 0x2262, "FF13:0001 62/62/0, 000C:0001 2/0/0"),
        (0x10f5, 0x5017, "FF03:FF00 64/30/30, 0001:0002 13/0/30, 0001:0080 3/0/0, 000C:0001 3/0/0, 0001:0006 17/2/0"),
        (0x1e7d, 0x2c8e, "FF00:0001 65/65/0, 0001:0006 9/0/0, 0001:0002 12/0/0, 000C:0001 3/0/0, 0001:0080 2/0/0"),
        (0x413c, 0x211d, "FF00:0001 65/65/65, 0001:0006 9/2/0, 0001:0080 2/0/0, 000C:0001 5/0/0, 0001:0006 31/0/0"),
        (0x413c, 0x302d, "FF00:0001 65/65/0, 0001:0002 12/0/0, 0001:0006 9/0/0, 000C:0001 3/0/0"),
        (0x413c, 0x3029, "FF00:0001 65/65/0, 0001:0006 9/0/0, 000C:0001 3/0/0, 0001:0002 12/0/0"),
        (0x0461, 0x4ec0, "FF00:0001 65/65/65, 0001:0006 9/0/0, 0001:0002 12/0/0, 000C:0001 3/0/0"),
        (0x054c, 0x0ebf, "FF04:0001 64/64/0, FF13:0001 62/62/0, 000C:0001 2/0/0"),
        (0x054c, 0x0ec2, "FF04:0001 64/64/0, FF01:0020 8/0/0, FF13:0001 62/62/0, 000C:0001 2/0/0, FF03:0020 0/0/35"),
        (0x054c, 0x0faf, "FF90:FF00 65/65/65, 0001:0006 9/0/0, 0001:0002 9/0/0, 000C:0001 3/0/0"),
        (0x054c, 0x0ecc, "FF01:0020 64/0/64, FF00:0001 46/0/257, FF03:0002 2/0/0, FF03:0001 271/271/271"),
        (0x0ecb, 0x206b, "0001:0000 2/0/64, 000C:0001 3/0/0"),
        (0x0ecb, 0x2047, "FF00:0001 2/0/64"),
        (0x0ecb, 0x2115, "0001:0000 2/0/65, 000B:0005 3/3/0"),
        (0x0ecb, 0x203c, "FF00:0001 64/64/64, 000C:0001 5/0/0"),
        (0x0ecb, 0x203e, "FF00:0001 64/64/64, 000C:0001 5/0/0"),
        (0x0ecb, 0x205c, "FF13:0001 3/62/17, 000C:0001 2/0/0, 000B:0005 2/2/0"),
        (0x0ecb, 0x2069, "FF13:0001 2/62/64, FF99:0001 2/0/64, 000B:0005 2/2/0"),
        (0x0ecb, 0x2088, "FF13:0001 64/62/64, FF99:0001 2/0/64, 000B:0005 2/2/0"),
        (0x0ecb, 0x213b, "FF12:0001 64/64/64, FF13:0001 62/62/0, 000C:0001 2/0/0, 000B:0005 2/2/0"),
        (0x1395, 0x0303, "FFFF:0001 107/107/0, 000C:0001 2/0/0"),
        (0x0b0e, 0x2e51, "FF00:0005 64/64/2, FF99:0001 2/0/64, FF13:0001 62/62/0, 000B:0005 3/3/0, 000C:0001 3/3/0"),
        (
            0x3837,
            0x6045,
            "FF90:0001 64/64/0, 000B:0001 3/3/0, 000C:0001 3/0/0, FF21:0001 2/16/16, FF22:0001 0/0/64, FF82:0001 64/64/0",
        ),
        (
            0x3837,
            0x600a,
            "FF90:0001 64/64/0, 000B:0001 3/3/0, FF82:0001 64/64/0, FF21:0001 2/2/16, FF22:0001 0/0/64, 000C:0001 3/0/0",
        ),
        (0x291d, 0x385d, "FF90:0001 64/64/0, 000B:0001 3/3/0, 000C:0001 2/16/16, FF21:0001 2/2/16, FF82:0001 64/64/0"),
        (0x3837, 0x6011, "FF07:0222 64/64/0, 000C:0001 62/62/0, 000B:0005 2/2/0, 000C:0001 32/32/0"),
        (0x373b, 0x1262, "FF90:0001 64/64/0, 000C:0001 3/0/0, 000B:0001 3/3/0, FF82:0001 64/64/0"),
        (0x373b, 0x12d6, "FF90:0001 64/64/0, 000C:0001 3/0/0, 000B:0001 3/3/0, FF82:0001 64/64/0"),
        (0x36f9, 0xc001, "FF90:0001 64/64/0, FF21:0001 2/16/16, FF22:0001 0/0/64, 000C:0001 3/0/0, FF82:0001 64/64/0"),
        (0x35bb, 0xa00b, "FF02:0002 64/64/0, FF02:0002 64/64/0, FF02:0002 64/64/0, 000B:0005 3/3/0, 000C:0001 3/0/0"),
        (0x35d8, 0x0133, "000C:0001 64/64/0, 000C:0001 3/0/0, FF02:0002 64/64/0, 000B:0005 3/3/0, FF02:0002 65/65/0"),
        (0x0db0, 0x9e22, "FF0D:00B0 65/65/0, FF0A:0001 65/65/0, 0001:0006 9/0/0, 0001:0002 13/0/0, 000C:0001 5/0/0"),
        (0x0db0, 0x1fc6, "00FF:0001 65/65/0, 0001:0006 9/2/0, FF0D:00B0 64/0/0, 0001:0002 13/0/0, 000C:0001 3/0/0"),
        (0x0db0, 0x1620, "00FF:0001 65/65/0, FF00:0001 4/0/0, FF00:0000 0/0/64, FE00:0000 0/0/11, FF0D:00B0 64/0/0"),
    ];

    fn collections(text: &str) -> Vec<Caps> {
        let one = |part: &str| {
            let (place, lengths) = part.split_once(' ').unwrap();
            let (page, usage) = place.split_once(':').unwrap();
            let n: Vec<u16> = lengths.split('/').map(|n| n.parse().unwrap()).collect();
            let [page, usage] = [page, usage].map(|text| u16::from_str_radix(text, 16).unwrap());
            Caps { page, usage, input: n[0], output: n[1], feature: n[2] }
        };
        text.split(", ").map(one).collect()
    }

    #[test]
    fn real_receivers_have_one_channel() {
        for (vendor, product, text) in SEEN {
            let all = collections(text);
            let known = PRODUCTS.iter().find(|p| (p.vendor, p.product) == (*vendor, *product)).unwrap();
            for one in &all {
                assert_eq!(known.family.channel(one), *one == all[0], "{product:04x} with {one:04x?}");
            }
        }
    }

    /// The first of the three equal collections takes the question but has no answer.
    #[test]
    fn hecate_may_answer_in_another_collection() {
        let ask = || asked("D0 35 BB 01");
        let steps = [ask(), Silence, ask(), say("D0 35 BB 0A 00 01 5A 00")];
        let device = fake::device_with(0x35bb, 0xa00b, &[channel(Hecate); 3], &steps);
        assert_eq!((read(&device)[0].level, device.fake.as_ref().unwrap().left()), (Some(90), 0));
    }

    #[test]
    fn others_of_the_same_brands_are_left_alone() {
        let everything: Vec<Caps> = PRODUCTS.iter().map(|p| channel(p.family)).collect();
        for (vendor, product, why) in [
            (0x1e7d, 0x3a34, "ROCCAT Elo 7.1 USB has a cable"),
            (0x1e7d, 0x2c8b, "ROCCAT Kone XP has a cable"),
            (0x1e7d, 0x2cb8, "dock of the Kone XP Air, with another protocol"),
            (0x0ecb, 0x2039, "JBL Quantum 400 has a cable"),
            (0x0b0e, 0x2510, "Jabra Evolve2 40 has a cable"),
            (0x0b0e, 0x1142, "Jabra Engage 75 is a base"),
            (0x054c, 0x0e53, "Sony INZONE H9 uses a serial port"),
            (0x1395, 0x009a, "EPOS GSP 370 uses a serial port"),
            (0x10d6, 0xb011, "report 55 can update an Actions chip"),
            (0x0db0, 0x0076, "MSI Mystic Light is not a mouse"),
        ] {
            assert!(!(DRIVER.supports)(&fake::device_with(vendor, product, &everything, &[])), "{why}");
        }
    }
}
