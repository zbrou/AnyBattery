//! Batteries that Windows already knows about: bluetooth devices, Xbox controllers and the
//! computer's own.
//!
//! Nothing here talks to a device, so nothing can wake it up or connect it. Windows keeps the
//! last level that each bluetooth device sent in a property of its node, the one that
//! Settings > Bluetooth shows. It is not documented, but every program of this kind reads it:
//! `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`, a byte from 0 to 100 where 0 means that no level has
//! ever arrived. A level stays there after the device leaves, so the connection has to be
//! checked apart. Windows does not say whether a bluetooth device is charging.
//!
//! A device has one node of its own and one per service (`BTHENUM\DEV_…`, `BTHENUM\{0000111E-…`):
//!
//! - With bluetooth LE the level is in the node of the device.
//! - With classic bluetooth it is in the node of the hands-free service, but only the one of the
//!   device knows whether it is connected.
//! - The same earbuds may use both, each with its own level, and the one without connection
//!   is old (BatteryHub #5370). Between two good ones LE is better: hands-free only knows
//!   a few steps in some phones (HaloBattery #774).
//!
//! All the nodes of a device share its container ID. Sources:
//! - <https://github.com/krisgfx9/Wireless-Device-Battery-Monitor> (`src/drivers/generic.cpp`)
//! - <https://github.com/battery-hub/battery-hub> (`src/main/batteries/SystemBatteries.cs`)
//! - <https://github.com/devyujie/earbuddy> (`docs/dev/windows-reading.md`)

use crate::drivers::gamepads::{self, Slot};
use crate::hid;
use crate::model::{Kind, Power, Reading};
use crate::win::{fingerprint, narrow, optional_function, wide};
use std::mem::transmute;
use std::ptr::null;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::Properties::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Power::*;
use windows_sys::core::GUID;

pub fn read() -> Vec<Reading> {
    let mut readings = bluetooth(&bluetooth_nodes());
    readings.extend(gamepads::xbox(&xbox_slots(), &readings));
    readings.extend(computer());
    readings
}

// ---- bluetooth

const BATTERY_LEVEL: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
const CLASS_OF_DEVICE: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a), pid: 10 };
const IS_CONNECTED: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29), pid: 15 };

/// Identity that Windows gives to a physical device, shared by all its nodes.
type Container = [u8; 16];

/// One node of a bluetooth device.
struct Node {
    container: Container,
    /// Bluetooth LE, or the classic one.
    low_energy: bool,
    level: Option<u8>,
    /// Only in the node of the device itself, not in the ones of its services.
    device: Option<Device>,
}

struct Device {
    connected: bool,
    name: String,
    kind: Kind,
}

/// One reading for each device that is connected and has given a level.
fn bluetooth(nodes: &[Node]) -> Vec<Reading> {
    let mut seen: Vec<Container> = Vec::new();
    let mut readings = Vec::new();
    for node in nodes {
        if seen.contains(&node.container) {
            continue;
        }
        seen.push(node.container);
        let same = || nodes.iter().filter(|n| n.container == node.container);
        let connected = |low_energy: bool| {
            same().filter(|n| n.low_energy == low_energy).find_map(|n| n.device.as_ref().filter(|d| d.connected))
        };
        let found = [true, false].into_iter().find_map(|low_energy| {
            let level = same().filter(|n| n.low_energy == low_energy).find_map(|n| n.level)?;
            Some((level, connected(low_energy)?))
        });
        let Some((level, device)) = found else { continue };
        // The other link may know better what it is.
        let kinds = [device].into_iter().chain(same().filter_map(|n| n.device.as_ref())).map(|d| d.kind);
        let kind = kinds.into_iter().find(|k| *k != Kind::Other).unwrap_or(Kind::Other);
        let name = if device.name.is_empty() { "Bluetooth" } else { &device.name };
        // The container comes from the bluetooth address, which must not reach the settings file.
        let text: String = node.container.iter().map(|byte| format!("{byte:02x}")).collect();
        readings.push(Reading::new(format!("bt:{:08x}", fingerprint(&text)), name, kind).level(level));
    }
    readings
}

fn bluetooth_nodes() -> Vec<Node> {
    let mut found = Vec::new();
    let mut parts = None;
    for (enumerator, low_energy) in [("BTHLE", true), ("BTHLEDEVICE", true), ("BTHENUM", false), ("BTHHFENUM", false)] {
        for (id, node) in nodes(enumerator) {
            let level =
                property(node, &BATTERY_LEVEL, DEVPROP_TYPE_BYTE).and_then(|[level]| (1..=100).contains(&level).then_some(level));
            let itself = id.to_uppercase().contains("\\DEV_");
            if level.is_none() && !itself {
                continue;
            }
            let Some(container) = container(node) else { continue };
            let device = itself.then(|| {
                let name = hid::node_text(node, &DEVPKEY_NAME).unwrap_or_default();
                let kind = property(node, &CLASS_OF_DEVICE, DEVPROP_TYPE_UINT32)
                    .and_then(|class| kind_of_class(u32::from_le_bytes(class)))
                    .or_else(|| category(node).and_then(|category| kind_of_category(&category)))
                    .or_else(|| kind_of_parts(parts.get_or_insert_with(input_parts), container))
                    .unwrap_or_else(|| Kind::guess(&name));
                Device { connected: is_connected(node), name, kind }
            });
            found.push(Node { container, low_energy, level, device });
        }
    }
    found
}

/// From the class that classic devices announce.
fn kind_of_class(class: u32) -> Option<Kind> {
    let (major, minor) = (class >> 8 & 0x1f, class >> 2 & 0x3f);
    match major {
        4 => Some(Kind::Headset),
        5 => match (minor & 0x0f, minor >> 4) {
            (1 | 2, _) => Some(Kind::Gamepad),
            (_, 1 | 3) => Some(Kind::Keyboard),
            (_, 2) => Some(Kind::Mouse),
            _ => None,
        },
        _ => None,
    }
}

/// From the category under which Windows files the device in Settings, such as "Input.Mouse".
fn kind_of_category(category: &str) -> Option<Kind> {
    const CATEGORIES: &[(&str, Kind)] = &[
        ("Audio.", Kind::Headset),
        ("Communication.Headset", Kind::Headset),
        ("Input.Gaming", Kind::Gamepad),
        ("Input.Keyboard", Kind::Keyboard),
        ("Input.Mouse", Kind::Mouse),
    ];
    CATEGORIES.iter().find(|(start, _)| category.starts_with(start)).map(|(_, kind)| *kind)
}

/// From what the device turned into inside Windows. A gaming mouse often has a keyboard part for
/// its macros, and a keyboard with a knob a mouse part, so both together say nothing. Two
/// keyboard parts are a keyboard.
fn kind_of_parts(parts: &[(Container, Kind)], container: Container) -> Option<Kind> {
    let count = |kind| parts.iter().filter(|part| **part == (container, kind)).count();
    match (count(Kind::Keyboard), count(Kind::Mouse)) {
        (0, 0) | (1, 1..) => None,
        (0, _) => Some(Kind::Mouse),
        _ => Some(Kind::Keyboard),
    }
}

/// All the keyboards and mice, with the device they are part of.
fn input_parts() -> Vec<(Container, Kind)> {
    const KEYBOARDS: u128 = 0x4d36e96b_e325_11ce_bfc1_08002be10318;
    const MICE: u128 = 0x4d36e96f_e325_11ce_bfc1_08002be10318;
    let parts = nodes("HID").into_iter().filter_map(|(_, node)| {
        let class = property(node, &DEVPKEY_Device_ClassGuid, DEVPROP_TYPE_GUID)?;
        let kind = if class == guid_bytes(KEYBOARDS) {
            Kind::Keyboard
        } else if class == guid_bytes(MICE) {
            Kind::Mouse
        } else {
            return None;
        };
        Some((container(node)?, kind))
    });
    parts.collect()
}

/// A GUID as it lies in memory: the first three groups are little endian.
const fn guid_bytes(guid: u128) -> [u8; 16] {
    let g = guid.to_be_bytes();
    [g[3], g[2], g[1], g[0], g[5], g[4], g[7], g[6], g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]]
}

// ---- device nodes

/// The nodes below one of the enumerators of Windows that are present now, with their IDs.
fn nodes(enumerator: &str) -> Vec<(String, u32)> {
    let located = node_ids(enumerator).into_iter().filter_map(|id| {
        let mut node = 0u32;
        // SAFETY: the ID ends in zero.
        let status = unsafe { CM_Locate_DevNodeW(&mut node, wide(&id).as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
        (status == CR_SUCCESS).then_some((id, node))
    });
    located.collect()
}

fn node_ids(enumerator: &str) -> Vec<String> {
    let filter = wide(enumerator);
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    // The list may grow between both calls, for example when a device connects.
    for _ in 0..4 {
        let mut length = 0u32;
        // SAFETY: the filter ends in zero and the list has the length that Windows asked for.
        let (list, status) = unsafe {
            if CM_Get_Device_ID_List_SizeW(&mut length, filter.as_ptr(), flags) != CR_SUCCESS {
                break;
            }
            let mut list = vec![0u16; length as usize + 1];
            let status = CM_Get_Device_ID_ListW(filter.as_ptr(), list.as_mut_ptr(), length, flags);
            (list, status)
        };
        if status == CR_SUCCESS {
            return list.split(|unit| *unit == 0).filter(|id| !id.is_empty()).map(narrow).collect();
        }
        if status != CR_BUFFER_SMALL {
            break;
        }
    }
    Vec::new()
}

/// Property of a node, if it has it with that type and that length.
fn property<const N: usize>(node: u32, key: &DEVPROPKEY, wanted: DEVPROPTYPE) -> Option<[u8; N]> {
    let mut data = [0u8; N];
    let (mut size, mut kind) = (N as u32, 0);
    // SAFETY: the size matches the buffer.
    let status = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, data.as_mut_ptr(), &mut size, 0) };
    (status == CR_SUCCESS && kind == wanted && size as usize == N).then_some(data)
}

/// The container of the computer itself is not a device.
fn container(node: u32) -> Option<Container> {
    const COMPUTER: Container = guid_bytes(0x00000000_0000_0000_ffff_ffffffffffff);
    property(node, &DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID).filter(|id| *id != COMPUTER && *id != [0; 16])
}

/// First category of the list that Windows gives to a device.
fn category(node: u32) -> Option<String> {
    let mut data = [0u16; 256];
    let (mut size, mut kind) = (size_of_val(&data) as u32, 0);
    // SAFETY: the size matches the buffer.
    let status = unsafe {
        CM_Get_DevNode_PropertyW(node, &DEVPKEY_DeviceContainer_Category, &mut kind, data.as_mut_ptr().cast(), &mut size, 0)
    };
    (status == CR_SUCCESS && kind == DEVPROP_TYPE_STRING_LIST).then(|| narrow(&data))
}

/// Whether a bluetooth device is connected, asked to the node of the device. Windows says it with
/// a documented mark, and also with a property that other programs trust. Paired devices that
/// are away keep a node that looks right otherwise.
fn is_connected(node: u32) -> bool {
    let (mut status, mut problem) = (0, 0);
    // SAFETY: two plain numbers to fill in.
    let result = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) };
    let away = property(node, &IS_CONNECTED, DEVPROP_TYPE_BOOLEAN) == Some([0]);
    result == CR_SUCCESS && status & (DN_DEVICE_DISCONNECTED | DN_HAS_PROBLEM) == 0 && !away
}

// ---- Xbox controllers

/// Ask XInput about its four controllers. The library is only loaded when there is one.
fn xbox_slots() -> Vec<Slot> {
    /// Interface of everything that XInput can use.
    const XUSB: GUID = GUID::from_u128(0xec87f1e3_c13b_4100_b5f7_8b84d54260cb);
    const LIBRARY: &str = "xinput1_4.dll";
    /// `XInputGetCapabilitiesEx`, which gives the product number, has no name.
    const CAPABILITIES: usize = 108;
    /// The controller, not a headset plugged into it.
    const GAMEPAD: u8 = 0;

    let mut length = 0u32;
    // SAFETY: a number to fill in and a class.
    let status = unsafe { CM_Get_Device_Interface_List_SizeW(&mut length, &XUSB, null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
    // An empty list still has its final zero.
    if status != CR_SUCCESS || length <= 1 {
        return Vec::new();
    }
    let Some(battery) = optional_function(LIBRARY, c"XInputGetBatteryInformation") else { return Vec::new() };
    // SAFETY: both functions have had these parameters since Windows 8, and the library stays
    // loaded. The second one fills in 32 bytes, and its buffer has 64.
    unsafe {
        let battery: unsafe extern "system" fn(u32, u8, *mut [u8; 2]) -> u32 = transmute(battery);
        let capabilities: Option<unsafe extern "system" fn(u32, u32, u32, *mut [u32; 16]) -> u32> =
            transmute(GetProcAddress(GetModuleHandleW(wide(LIBRARY).as_ptr()), CAPABILITIES as *const u8));
        let slots = (0..4).filter_map(|slot| {
            let mut state = [0u8; 2];
            if battery(slot, GAMEPAD, &mut state) != ERROR_SUCCESS {
                return None;
            }
            let mut data = [0u32; 16];
            if capabilities.is_none_or(|ask| ask(1, slot, 0, &mut data) != ERROR_SUCCESS) {
                data = [0; 16];
            }
            let (vendor, product) = (data[5] as u16, (data[5] >> 16) as u16);
            Some(Slot { vendor, product, battery: state[0], level: state[1] })
        });
        slots.collect()
    }
}

// ---- the computer

fn computer() -> Option<Reading> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: a structure to fill in.
    let known = unsafe { GetSystemPowerStatus(&mut status) } != 0;
    let reading = known.then(|| laptop(&status)).flatten()?;
    (!has_ups()).then_some(reading)
}

fn laptop(status: &SYSTEM_POWER_STATUS) -> Option<Reading> {
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    const CHARGING: u8 = 8;
    let (flags, level) = (status.BatteryFlag, status.BatteryLifePercent);
    if flags == UNKNOWN || flags & NO_BATTERY != 0 || level > 100 {
        return None;
    }
    let power = match (flags & CHARGING != 0, status.ACLineStatus) {
        // Plugged in and not charging: full, or at the limit that the user chose. No limit is lower.
        (false, 1) if level >= 50 => Power::Full,
        (true, _) | (_, 1) => Power::Charging,
        _ => Power::OnBattery,
    };
    Some(Reading::new("computer".into(), "Computer", Kind::Computer).level(level).power(power))
}

/// A desktop computer with an uninterruptible power supply looks like a laptop.
fn has_ups() -> bool {
    let Some(ask) = optional_function("powrprof.dll", c"GetPwrCapabilities") else { return false };
    let mut capabilities = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: the function has these parameters, and it gets a structure to fill in.
    let known = unsafe {
        let ask: unsafe extern "system" fn(*mut SYSTEM_POWER_CAPABILITIES) -> u8 = transmute(ask);
        ask(&mut capabilities) != 0
    };
    known && capabilities.BatteriesAreShortTerm != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const LE: bool = true;
    const CLASSIC: bool = false;

    fn device(container: u8, low_energy: bool, connected: bool, level: Option<u8>) -> Node {
        let device = Device { connected, name: format!("Device {container}"), kind: Kind::Other };
        Node { container: [container; 16], low_energy, level, device: Some(device) }
    }

    fn service(container: u8, level: u8) -> Node {
        Node { container: [container; 16], low_energy: CLASSIC, level: Some(level), device: None }
    }

    fn levels(nodes: &[Node]) -> Vec<u8> {
        bluetooth(nodes).into_iter().filter_map(|r| r.level).collect()
    }

    #[test]
    fn a_device_shows_the_level_of_the_link_that_is_up() {
        // Earbuds: an old level from LE and the good one from hands-free (BatteryHub #5370).
        assert_eq!(levels(&[device(1, LE, false, Some(100)), device(1, CLASSIC, true, None), service(1, 90)]), [90]);
        // A phone with both links up: hands-free only knows a few steps (HaloBattery #774).
        assert_eq!(levels(&[device(1, CLASSIC, true, None), service(1, 80), device(1, LE, true, Some(73))]), [73]);
        // An Xbox controller that is off keeps its level, and so does a headset.
        assert!(levels(&[device(1, LE, false, Some(75)), device(2, CLASSIC, false, None), service(2, 60)]).is_empty());
        // Connected, but it has not given any level.
        assert!(levels(&[device(1, LE, true, None)]).is_empty());
    }

    #[test]
    fn each_device_is_one_reading_with_its_own_identity() {
        let readings = bluetooth(&[device(1, LE, true, Some(50)), device(2, CLASSIC, true, None), service(2, 60)]);
        assert_eq!(readings.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Device 1", "Device 2"]);
        assert_ne!(readings[0].id, readings[1].id);
        assert_eq!(readings[0].id.len(), "bt:01234567".len());
        assert_eq!((readings[0].power, readings[0].certain), (Power::OnBattery, true));
    }

    #[test]
    fn either_node_can_tell_what_the_device_is() {
        let mut le = device(1, LE, true, Some(50));
        let mut classic = device(1, CLASSIC, false, None);
        classic.device.as_mut().unwrap().kind = Kind::Headset;
        assert_eq!(bluetooth(&[le, classic])[0].kind, Kind::Headset);
        le = device(1, LE, true, Some(50));
        le.device.as_mut().unwrap().kind = Kind::Keyboard;
        let mut classic = device(1, CLASSIC, false, None);
        classic.device.as_mut().unwrap().kind = Kind::Mouse;
        assert_eq!(bluetooth(&[classic, le])[0].kind, Kind::Keyboard);
    }

    #[test]
    fn knows_the_classes_of_bluetooth() {
        // Speaker (a real sound bar), headset, keyboard, mouse, both, joystick, gamepad and phone.
        let classes = [0x0414, 0x24_0404, 0x2540, 0x2580, 0x25c0, 0x0504, 0x2508, 0x5a_020c];
        let kinds = classes.map(kind_of_class);
        let [headset, keyboard, gamepad] = [Some(Kind::Headset), Some(Kind::Keyboard), Some(Kind::Gamepad)];
        assert_eq!(kinds, [headset, headset, keyboard, Some(Kind::Mouse), keyboard, gamepad, gamepad, None]);
    }

    #[test]
    fn knows_the_categories_of_windows() {
        assert_eq!(kind_of_category("Input.Gaming.Gamepad"), Some(Kind::Gamepad));
        assert_eq!(kind_of_category("Audio.Headphone"), Some(Kind::Headset));
        assert_eq!(kind_of_category("Communication.Headset.Bluetooth"), Some(Kind::Headset));
        assert_eq!(kind_of_category("Communication.Phone"), None);
        assert_eq!(kind_of_category("Input.Digitizer.Pen"), None);
    }

    #[test]
    fn the_parts_of_a_device_tell_what_it_is_when_they_are_clear() {
        let (keyboard, mouse) = (([1; 16], Kind::Keyboard), ([1; 16], Kind::Mouse));
        assert_eq!(kind_of_parts(&[keyboard], [1; 16]), Some(Kind::Keyboard));
        assert_eq!(kind_of_parts(&[mouse, mouse], [1; 16]), Some(Kind::Mouse));
        assert_eq!(kind_of_parts(&[keyboard, mouse], [1; 16]), None);
        assert_eq!(kind_of_parts(&[keyboard, mouse, keyboard], [1; 16]), Some(Kind::Keyboard));
        assert_eq!(kind_of_parts(&[keyboard], [2; 16]), None);
    }

    #[test]
    fn a_guid_is_compared_as_windows_stores_it() {
        let guid = GUID::from_u128(0x4d36e96b_e325_11ce_bfc1_08002be10318);
        let mut stored = guid.data1.to_le_bytes().to_vec();
        stored.extend(guid.data2.to_le_bytes());
        stored.extend(guid.data3.to_le_bytes());
        stored.extend(guid.data4);
        assert_eq!(guid_bytes(0x4d36e96b_e325_11ce_bfc1_08002be10318).to_vec(), stored);
    }

    /// Reads what Windows keeps about this computer. No device is opened.
    #[test]
    fn asking_windows_does_not_fail() {
        for reading in bluetooth(&bluetooth_nodes()) {
            assert!(reading.id.starts_with("bt:") && reading.level.is_some());
        }
        assert!(input_parts().iter().all(|(_, kind)| matches!(kind, Kind::Keyboard | Kind::Mouse)));
        assert!(nodes("DOES_NOT_EXIST").is_empty());
        computer();
    }

    #[test]
    fn the_battery_of_a_laptop() {
        let status = |flags, level, plugged| SYSTEM_POWER_STATUS {
            BatteryFlag: flags,
            BatteryLifePercent: level,
            ACLineStatus: plugged,
            ..Default::default()
        };
        let power = |flags, level, plugged| laptop(&status(flags, level, plugged)).map(|r| (r.level, r.power));
        assert_eq!(power(1, 80, 0), Some((Some(80), Power::OnBattery)));
        assert_eq!(power(9, 80, 1), Some((Some(80), Power::Charging)));
        assert_eq!(power(1, 80, 1), Some((Some(80), Power::Full)));
        assert_eq!(power(2, 20, 1), Some((Some(20), Power::Charging))); // just plugged in
        assert_eq!(power(128, 255, 1), None); // a desktop computer
        assert_eq!(power(255, 255, 255), None); // Windows does not know
        assert_eq!(laptop(&status(1, 80, 0)).unwrap().id, "computer");
    }
}
