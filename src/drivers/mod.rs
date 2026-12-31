//! How each brand gives its battery level.
//!
//! There is one module per brand, or per platform when several brands share the same
//! electronics. A driver has two functions:
//!
//! - `supports` looks at what Windows already knows (vendor, product, collections) and
//!   says whether the device is its own. It must not talk to the device.
//! - `read` asks the device and returns one [`Reading`] per battery.
//!
//! Rules for `read`:
//!
//! - Only ask. Never send anything that changes how the device works: no lighting, no
//!   profiles, no "software mode", no switch to another kind of report.
//! - Check that an answer belongs to the question. The brand's own program may be talking
//!   to the device at the same time.
//! - When a device that surely has a battery does not answer, return its reading without a
//!   level: it is off or asleep. If it is not sure that it has one, add [`Reading::unsure`].
//! - Return in about one second, also when nobody answers.
//! - Offsets are the ones Windows uses: byte 0 of every report is the report ID.
//! - A device that has one product number on its cable and another on its receiver keeps the
//!   same identity in both, so that it is one device for the user: use the number of the
//!   receiver in [`id_of`] and mark the cable with [`Reading::wired`].
//!
//! See `CONTRIBUTING.md` for a complete example with its test.

use crate::hid::HidDevice;
use crate::model::{Kind, Reading};

mod areson;
mod asus;
mod atk;
mod attackshark;
mod aula;
mod beiying;
mod bytech;
mod compx;
mod corsair;
mod drivercore;
mod endgame;
mod enthusiast;
mod evision;
mod evision_mouse;
pub mod gamepads;
mod glorious;
mod hfd;
mod hyperx;
mod incott;
mod keychron;
mod lofree;
mod logitech;
mod mchose;
mod mchose_mouse;
mod mice;
mod misc;
mod niceboy;
mod ninjutso;
mod nordic;
mod polite;
mod pulsar;
mod rapoo;
mod razer;
mod royuan;
mod royuan_mouse;
mod semico;
mod sinowealth;
mod sonix;
mod sparklink;
mod standard;
mod steelseries;
mod telink;
mod vaxee;
mod vgn;
mod xctech;
mod yjx;

pub struct Driver {
    /// Shown in reports.
    pub name: &'static str,
    pub supports: fn(&HidDevice) -> bool,
    pub read: fn(&HidDevice) -> Vec<Reading>,
}

/// The first one that supports a device gets it.
pub const DRIVERS: &[Driver] = &[
    logitech::DRIVER,
    razer::DRIVER,
    steelseries::DRIVER,
    corsair::DRIVER,
    hyperx::DRIVER,
    asus::DRIVER,
    aula::DRIVER,
    beiying::DRIVER,
    bytech::DRIVER,
    hfd::DRIVER,
    lofree::DRIVER,
    semico::DRIVER,
    evision::DRIVER,
    mchose::DRIVER,
    royuan::DRIVER,
    sonix::DRIVER,
    compx::DRIVER,
    atk::DRIVER,
    sparklink::DRIVER,
    areson::DRIVER,
    glorious::DRIVER,
    drivercore::DRIVER,
    sinowealth::DRIVER,
    attackshark::DRIVER,
    rapoo::DRIVER,
    nordic::DRIVER,
    evision_mouse::DRIVER,
    mchose_mouse::DRIVER,
    yjx::DRIVER,
    vaxee::DRIVER,
    vgn::DRIVER,
    incott::DRIVER,
    ninjutso::DRIVER,
    telink::DRIVER,
    niceboy::DRIVER,
    pulsar::DRIVER,
    xctech::DRIVER,
    endgame::DRIVER,
    enthusiast::DRIVER,
    royuan_mouse::DRIVER,
    keychron::DRIVER,
    misc::DRIVER,
    gamepads::DRIVER,
    standard::DRIVER,
];

/// Identity of a device in the settings file.
pub fn id(device: &HidDevice) -> String {
    format!("{:04x}:{:04x}", device.vendor, device.product)
}

/// Same, for a device that is known by another product number.
pub fn id_of(vendor: u16, product: u16) -> String {
    format!("{vendor:04x}:{product:04x}")
}

/// Identity of one of the devices behind a receiver that takes several.
pub fn slot_id(device: &HidDevice, slot: impl std::fmt::Display) -> String {
    format!("{:04x}:{:04x}:{slot}", device.vendor, device.product)
}

/// Name for a device that is in no table: what it calls itself, with the brand in front.
pub fn name_or(device: &HidDevice, brand: &str) -> String {
    let label = device.label.trim();
    if label.is_empty() {
        brand.to_string()
    } else if label.to_lowercase().contains(&brand.to_lowercase()) {
        label.to_string()
    } else {
        format!("{brand} {label}")
    }
}

/// Entry of a table of known products.
#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub product: u16,
    pub kind: Kind,
    pub name: &'static str,
}

pub fn find(table: &'static [Model], product: u16) -> Option<&'static Model> {
    table.iter().find(|m| m.product == product)
}

#[cfg(test)]
mod zoo;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{Caps, fake};

    #[test]
    fn names_carry_the_brand_once() {
        let mut device = fake::device(1, 2, Caps::default(), &[]);
        assert_eq!(name_or(&device, "Glorious"), "Glorious");
        device.label = "Model O Wireless".into();
        assert_eq!(name_or(&device, "Glorious"), "Glorious Model O Wireless");
        device.label = "GLORIOUS Model O".into();
        assert_eq!(name_or(&device, "Glorious"), "GLORIOUS Model O");
    }
}
