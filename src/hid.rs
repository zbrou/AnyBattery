//! HID devices: find them, open them and talk to them.
//!
//! Every buffer follows the Windows convention: byte 0 is the report ID, or zero
//! when the device does not number its reports, and the data starts at byte 1.

use crate::win::{Owned, fingerprint, narrow, wide};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Devices::Properties::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// What one collection of a device accepts. Lengths include the report ID byte.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Caps {
    pub page: u16,
    pub usage: u16,
    pub input: u16,
    pub output: u16,
    pub feature: u16,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Collection {
    pub caps: Caps,
    /// USB interface number (MI_xx), when the device has several.
    pub interface: Option<u8>,
    /// Battery level in one of the places of the HID standard, if there is one.
    pub battery: Option<BatteryField>,
    path: Vec<u16>,
}

impl Collection {
    /// The gamepad that Windows makes out of an Xbox controller. Nobody may read it: XInput
    /// loses the controller, and the game with it.
    pub fn is_xinput(&self) -> bool {
        narrow(&self.path).to_lowercase().contains("&ig_")
    }
}

/// Where a collection keeps a battery level that any program can read, because it is declared the
/// way the HID standard says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BatteryField {
    pub page: u16,
    pub usage: u16,
    /// ID of the report that carries it.
    pub report: u8,
    /// It is in a feature report, not in an input report.
    pub feature: bool,
    /// Values that mean empty and full.
    pub range: (i32, i32),
    /// Inner collection. Only Windows needs it.
    pub link: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bus {
    Usb,
    Bluetooth,
    /// Created by a driver or a program, not a real device.
    Virtual,
}

/// A physical device or receiver with all its collections.
#[derive(Clone, Debug)]
pub struct HidDevice {
    pub vendor: u16,
    pub product: u16,
    pub release: u16,
    pub bus: Bus,
    /// Product name the device gave to Windows when it was plugged in.
    pub label: String,
    /// Tells two identical devices apart. Says nothing about the serial number.
    pub place: u32,
    pub collections: Vec<Collection>,
    #[cfg(test)]
    pub fake: Option<fake::Script>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    /// Read and write reports.
    Talk,
    /// Only feature reports. Works on mice and keyboards, which Windows keeps for itself.
    Features,
    /// Only read what the device sends by itself. Nothing can be written by mistake.
    Listen,
}

/// An open collection. Tests use a scripted one instead of the real thing.
pub trait Port {
    fn caps(&self) -> Caps;
    /// Send an output report. Short ones are filled up with zeros.
    fn write(&mut self, report: &[u8]) -> bool;
    /// Limit a write to the time remaining in a multi-report exchange.
    fn write_with_timeout(&mut self, report: &[u8], timeout: Duration) -> bool {
        !timeout.is_zero() && self.write(report)
    }
    /// Send an output report through the control pipe.
    fn set_output(&mut self, report: &[u8]) -> bool;
    /// Wait for the next input report.
    fn read(&mut self, timeout: Duration) -> Option<Vec<u8>>;
    /// Ask for an input report through the control pipe.
    fn get_input(&mut self, id: u8) -> Option<Vec<u8>>;
    fn set_feature(&mut self, report: &[u8]) -> bool;
    fn get_feature(&mut self, id: u8) -> Option<Vec<u8>>;
    /// One feature request and response on an overlapped handle, sharing a deadline.
    fn query_feature(&mut self, request: &[u8], delay: Duration, budget: Duration) -> Option<Vec<u8>> {
        let start = Instant::now();
        if !self.set_feature(request) || start.elapsed() + delay >= budget {
            return None;
        }
        self.pause(delay);
        self.get_feature(*request.first()?)
    }
    /// Ask for a standard battery level: the value as it comes, and whether it is charging.
    fn battery(&mut self, _field: &BatteryField) -> Option<(i32, bool)> {
        None
    }
    /// Same for a report that is shorter than the longest one of its collection. Windows passes the
    /// length on, and some devices refuse to give more bytes than the report has.
    fn get_short_feature(&mut self, id: u8, _length: u16) -> Option<Vec<u8>> {
        self.get_feature(id)
    }
    /// Forget input reports that arrived before now.
    fn flush(&mut self);
    fn pause(&mut self, time: Duration);

    /// Input reports until `accept` returns something or the time is over.
    fn wait_for<T>(&mut self, timeout: Duration, mut accept: impl FnMut(&[u8]) -> Option<T>) -> Option<T>
    where
        Self: Sized,
    {
        wait_for(self, timeout, &mut accept)
    }
}

/// Same as [`Port::wait_for`], usable on a boxed port.
pub fn wait_for<T>(port: &mut dyn Port, timeout: Duration, accept: &mut dyn FnMut(&[u8]) -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        let left = timeout.checked_sub(start.elapsed())?;
        let report = port.read(left)?;
        if let Some(found) = accept(&report) {
            return Some(found);
        }
    }
}

/// Send a report and wait for the answer that `accept` recognises.
pub fn ask<T>(port: &mut dyn Port, request: &[u8], timeout: Duration, mut accept: impl FnMut(&[u8]) -> Option<T>) -> Option<T> {
    port.flush();
    if !port.write(request) {
        return None;
    }
    wait_for(port, timeout, &mut accept)
}

/// Share a single deadline between sending the question and collecting its reply.
pub fn ask_within<T>(
    port: &mut dyn Port,
    request: &[u8],
    budget: Duration,
    mut accept: impl FnMut(&[u8]) -> Option<T>,
) -> Option<T> {
    let start = Instant::now();
    port.flush();
    if !port.write_with_timeout(request, budget.checked_sub(start.elapsed())?) {
        return None;
    }
    wait_for(port, budget.checked_sub(start.elapsed())?, &mut accept)
}

/// Is somebody at the computer whose hands are still? Waits a moment for them to stop.
///
/// For keyboards that take a question badly: one that is asked while a key goes up can lose that
/// key, and Windows then repeats it, and one that is asked when nobody is there wakes up for nothing.
pub fn hands_still() -> bool {
    const THERE: u32 = 30_000;
    /// More than Windows takes to repeat a key, so that a key that is held down counts as movement.
    const STILL: u32 = 600;
    let start = Instant::now();
    while !cfg!(test) {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: the structure says its own size.
        let idle = unsafe { if GetLastInputInfo(&mut last) == 0 { THERE } else { GetTickCount().wrapping_sub(last.dwTime) } };
        if idle >= STILL || start.elapsed() > Duration::from_millis(STILL as u64) {
            return (STILL..THERE).contains(&idle);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Same, for devices that leave the answer in a feature report. It takes them a moment to have it
/// ready, so they are looked at up to `looks` times, `pause` apart.
pub fn ask_by_feature<T>(
    port: &mut dyn Port,
    request: &[u8],
    pause: Duration,
    looks: usize,
    mut accept: impl FnMut(&[u8]) -> Option<T>,
) -> Option<T> {
    let id = *request.first()?;
    if !port.set_feature(request) {
        return None;
    }
    (0..looks).find_map(|_| {
        port.pause(pause);
        accept(&port.get_feature(id)?)
    })
}

impl HidDevice {
    pub fn is(&self, vendor: u16, product: u16) -> bool {
        self.vendor == vendor && self.product == product
    }

    /// Name of its maker. Windows does not keep it, so the device is asked for this text, as
    /// any program that lists USB devices does.
    pub fn maker(&self) -> Option<String> {
        #[cfg(test)]
        if let Some(fake) = &self.fake {
            return fake.maker();
        }
        let handle = open_path(&self.collections.first()?.path, Access::Features)?;
        let mut text = [0u16; 127];
        // SAFETY: the size is the one of the buffer, in bytes.
        let given = unsafe { HidD_GetManufacturerString(handle.0, text.as_mut_ptr().cast(), size_of_val(&text) as u32) != 0 };
        given.then(|| narrow(&text).trim().to_string())
    }

    pub fn has(&self, wanted: impl Fn(&Collection) -> bool) -> bool {
        self.collections.iter().any(wanted)
    }

    /// Open the first collection that `wanted` accepts and Windows lets us use.
    pub fn open(&self, access: Access, wanted: impl Fn(&Collection) -> bool) -> Option<Box<dyn Port>> {
        #[cfg(test)]
        if let Some(fake) = &self.fake {
            fake::note(self);
            return self.collections.iter().find(|c| wanted(c)).map(|c| fake.port(self, c.caps));
        }
        self.collections
            .iter()
            .filter(|c| wanted(c))
            .find_map(|c| HidPort::open(c, access).map(|port| Box::new(port) as Box<dyn Port>))
    }

    /// What a device has said on its own since the last scan, for the ones that cannot be asked.
    ///
    /// Windows keeps the last 32 reports of a collection for everyone who has it open, so it stays
    /// open from one scan to the next. Nothing is ever sent. The first time there is nothing kept
    /// yet: then it waits up to `first`, or until `enough` likes a report.
    pub fn overheard(
        &self,
        wanted: impl Fn(&Collection) -> bool,
        first: Duration,
        enough: impl Fn(&[u8]) -> bool,
    ) -> Vec<Vec<u8>> {
        let mut heard = Vec::new();
        let Some(collection) = self.collections.iter().find(|c| wanted(c)) else { return heard };
        #[cfg(test)]
        if let Some(fake) = &self.fake {
            fake::note(self);
            let mut port = fake.port(self, collection.caps);
            heard.extend(std::iter::from_fn(|| port.read(Duration::ZERO)));
            return heard;
        }
        let kept = {
            let mut listeners = LISTENERS.lock().unwrap_or_else(PoisonError::into_inner);
            listeners.retain(|l| l.used.elapsed() < LISTENER_LIFE);
            listeners.iter().position(|l| l.path == collection.path).map(|at| listeners.swap_remove(at).port)
        };
        let new = kept.is_none();
        let Some(mut port) = kept.or_else(|| HidPort::open(collection, Access::Listen)) else { return heard };
        let mut end = Instant::now() + if new { first } else { Duration::ZERO };
        while heard.len() < 100
            && let Some(report) = port.read(end.saturating_duration_since(Instant::now()).max(Duration::from_millis(5)))
        {
            if enough(&report) {
                end = Instant::now();
            }
            heard.push(report);
        }
        // Silence can also mean that the device was unplugged and this is not the same one.
        if heard.is_empty() && !new {
            let Some(fresh) = HidPort::open(collection, Access::Listen) else { return heard };
            port = fresh;
        }
        let listener = Listener { path: collection.path.clone(), port, used: Instant::now() };
        LISTENERS.lock().unwrap_or_else(PoisonError::into_inner).push(listener);
        heard
    }
}

/// A collection that stays open because its device only talks when it wants to.
struct Listener {
    path: Vec<u16>,
    port: HidPort,
    used: Instant,
}

static LISTENERS: Mutex<Vec<Listener>> = Mutex::new(Vec::new());

/// A device that nobody asked for in this time is gone.
const LISTENER_LIFE: Duration = Duration::from_secs(3 * 3600);

/// All HID devices that are present. Sends nothing to them.
pub fn devices() -> Vec<HidDevice> {
    let mut found: Vec<(String, HidDevice)> = Vec::new();
    for path in interface_paths() {
        let Some((vendor, product, release, caps, battery)) = describe(&path) else { continue };
        let lower = narrow(&path).to_lowercase();
        let collection = Collection { caps, interface: interface_number(&lower), battery, path };
        let (root, label) = root_of(&collection.path);
        let same = |(key, device): &&mut (String, HidDevice)| *key == root && device.is(vendor, product);
        if let Some((_, device)) = found.iter_mut().find(same) {
            device.collections.push(collection);
            continue;
        }
        let bus = if root.starts_with("USB\\") {
            Bus::Usb
        } else if root.starts_with("BTH") {
            Bus::Bluetooth
        } else {
            Bus::Virtual
        };
        let device = HidDevice {
            vendor,
            product,
            release,
            bus,
            label,
            place: fingerprint(&root),
            collections: vec![collection],
            #[cfg(test)]
            fake: None,
        };
        found.push((root, device));
    }
    let mut devices: Vec<HidDevice> = found.into_iter().map(|(_, device)| device).collect();
    devices.sort_by_key(|d| (d.vendor, d.product, d.place));
    devices
}

fn interface_paths() -> Vec<Vec<u16>> {
    // SAFETY: the list is asked again if it grew between both calls.
    unsafe {
        let mut class = std::mem::zeroed();
        HidD_GetHidGuid(&mut class);
        for _ in 0..4 {
            let mut length = 0u32;
            if CM_Get_Device_Interface_List_SizeW(&mut length, &class, null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS
            {
                break;
            }
            let mut list = vec![0u16; length as usize + 1];
            let status =
                CM_Get_Device_Interface_ListW(&class, null(), list.as_mut_ptr(), length, CM_GET_DEVICE_INTERFACE_LIST_PRESENT);
            if status == CR_SUCCESS {
                return list
                    .split(|unit| *unit == 0)
                    .filter(|path| !path.is_empty())
                    .map(|path| path.iter().copied().chain(Some(0)).collect())
                    .collect();
            }
            if status != CR_BUFFER_SMALL {
                break;
            }
        }
    }
    Vec::new()
}

fn interface_number(path: &str) -> Option<u8> {
    let at = path.find("&mi_")? + 4;
    u8::from_str_radix(path.get(at..at + 2)?, 16).ok()
}

fn open_path(path: &[u16], access: Access) -> Option<Owned> {
    let (rights, flags) = match access {
        Access::Talk => (GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED),
        Access::Features => (0, 0),
        Access::Listen => (GENERIC_READ, FILE_FLAG_OVERLAPPED),
    };
    // SAFETY: the path ends in zero.
    let handle = unsafe {
        CreateFileW(path.as_ptr(), rights, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, flags, null_mut())
    };
    Owned::valid(handle)
}

fn describe(path: &[u16]) -> Option<(u16, u16, u16, Caps, Option<BatteryField>)> {
    let handle = open_path(path, Access::Features)?;
    // SAFETY: the structures are plain data and the preparsed data is freed.
    unsafe {
        let mut ids: HIDD_ATTRIBUTES = std::mem::zeroed();
        ids.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
        if HidD_GetAttributes(handle.0, &mut ids) == 0 {
            return None;
        }
        let mut parsed: PHIDP_PREPARSED_DATA = std::mem::zeroed();
        if HidD_GetPreparsedData(handle.0, &mut parsed) == 0 {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let status = HidP_GetCaps(parsed, &mut caps);
        let battery = battery_field(parsed);
        HidD_FreePreparsedData(parsed);
        if status != HIDP_STATUS_SUCCESS {
            return None;
        }
        let caps = Caps {
            page: caps.UsagePage,
            usage: caps.Usage,
            input: caps.InputReportByteLength,
            output: caps.OutputReportByteLength,
            feature: caps.FeatureReportByteLength,
        };
        Some((ids.VendorID, ids.ProductID, ids.VersionNumber, caps, battery))
    }
}

/// Look for a battery level in the places of the HID standard, the usual ones first: battery
/// strength, state of charge and remaining capacity. A feature report is better than an input
/// one, because it is meant to be asked for.
fn battery_field(parsed: PHIDP_PREPARSED_DATA) -> Option<BatteryField> {
    for (kind, feature) in [(HidP_Feature, true), (HidP_Input, false)] {
        for (page, usage) in [(0x06, 0x20), (0x85, 0x65), (0x85, 0x66)] {
            let mut found = [HIDP_VALUE_CAPS::default(); 4];
            let mut count = found.len() as u16;
            // SAFETY: the caller has not freed `parsed` yet, and the count is the one of the buffer.
            let status = unsafe { HidP_GetSpecificValueCaps(kind, page, 0, usage, found.as_mut_ptr(), &mut count, parsed) };
            if status == HIDP_STATUS_SUCCESS && count > 0 {
                let HIDP_VALUE_CAPS { ReportID: report, LinkCollection: link, LogicalMin, LogicalMax, .. } = found[0];
                return Some(BatteryField { page, usage, report, feature, range: (LogicalMin, LogicalMax), link });
            }
        }
    }
    None
}

/// Take the battery level out of a report, and whether the report says that it is charging.
fn battery_value(parsed: PHIDP_PREPARSED_DATA, field: &BatteryField, report: &[u8]) -> Option<(i32, bool)> {
    const BATTERY_PAGE: u16 = 0x85;
    const CHARGING: u16 = 0x44;
    let kind = if field.feature { HidP_Feature } else { HidP_Input };
    let mut report = report.to_vec(); // one of the two functions wants it writable
    let length = report.len() as u32;
    let mut value = 0u32;
    let mut active = [0u16; 32];
    let mut count = active.len() as u32;
    // SAFETY: the caller has not freed `parsed` yet, and each length is the one of its buffer.
    unsafe {
        let status = HidP_GetUsageValue(kind, field.page, field.link, field.usage, &mut value, parsed, report.as_ptr(), length);
        if status != HIDP_STATUS_SUCCESS {
            return None;
        }
        if HidP_GetUsages(kind, BATTERY_PAGE, 0, active.as_mut_ptr(), &mut count, parsed, report.as_mut_ptr(), length)
            != HIDP_STATUS_SUCCESS
        {
            count = 0;
        }
    }
    Some((value as i32, active.iter().take(count as usize).any(|usage| *usage == CHARGING)))
}

/// The device behind a collection: climbs to the USB device or the bluetooth
/// service and returns its Windows ID with the product name it announced.
fn root_of(path: &[u16]) -> (String, String) {
    // SAFETY: buffers and sizes match, and every status is checked.
    unsafe {
        let mut id = [0u16; 400];
        let mut size = size_of_val(&id) as u32;
        let mut kind = 0;
        let status = CM_Get_Device_Interface_PropertyW(
            path.as_ptr(),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            id.as_mut_ptr().cast(),
            &mut size,
            0,
        );
        let mut node = 0u32;
        if status != CR_SUCCESS || CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
            return (narrow(path), String::new());
        }
        let mut root = narrow(&id).to_uppercase();
        let mut label = String::new();
        for _ in 0..8 {
            let mut parent = 0u32;
            if CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS {
                break;
            }
            let mut size = size_of_val(&id) as u32;
            if CM_Get_DevNode_PropertyW(parent, &DEVPKEY_Device_InstanceId, &mut kind, id.as_mut_ptr().cast(), &mut size, 0)
                != CR_SUCCESS
            {
                break;
            }
            let name = narrow(&id).to_uppercase();
            if name.starts_with("USB\\ROOT_HUB") || !["HID\\", "USB\\", "BTH", "RZ", "LG"].iter().any(|p| name.starts_with(p)) {
                break;
            }
            // A hub above the device is a USB node too, but the device was found one step earlier.
            if root.starts_with("USB\\") && !root.contains("&MI_") {
                break;
            }
            node = parent;
            root = name;
            if let Some(text) = node_text(node, &DEVPKEY_Device_BusReportedDeviceDesc) {
                label = text;
            }
            if root.starts_with("BTH") {
                break;
            }
        }
        (root, label)
    }
}

/// Text property of a device node.
pub fn node_text(node: u32, key: &DEVPROPKEY) -> Option<String> {
    let mut data = [0u16; 256];
    let mut size = size_of_val(&data) as u32;
    let mut kind = 0;
    // SAFETY: the size matches the buffer.
    let status = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, data.as_mut_ptr().cast(), &mut size, 0) };
    (status == CR_SUCCESS && kind == DEVPROP_TYPE_STRING).then(|| narrow(&data).trim().to_string()).filter(|t| !t.is_empty())
}

struct HidPort {
    handle: Owned,
    event: Owned,
    caps: Caps,
}

impl HidPort {
    fn open(collection: &Collection, access: Access) -> Option<Self> {
        let handle = open_path(&collection.path, access)?;
        // SAFETY: no name and default security.
        let event = Owned::valid(unsafe { CreateEventW(null(), 1, 0, null()) })?;
        Some(HidPort { handle, event, caps: collection.caps })
    }

    /// Wait for a transfer that was started with `overlapped`, or cancel it.
    fn finish(&self, overlapped: &mut OVERLAPPED, started: i32, timeout: Duration) -> Option<u32> {
        let mut moved = 0u32;
        // SAFETY: the buffer and `overlapped` outlive the transfer: after a timeout it is
        // cancelled and we wait until Windows has let go of both.
        unsafe {
            if started == 0 && GetLastError() != ERROR_IO_PENDING {
                return None;
            }
            if WaitForSingleObject(self.event.0, timeout.as_millis().max(1) as u32) != WAIT_OBJECT_0 {
                // It can still have arrived at the last moment.
                CancelIoEx(self.handle.0, overlapped);
                return (GetOverlappedResult(self.handle.0, overlapped, &mut moved, 1) != 0).then_some(moved);
            }
            (GetOverlappedResult(self.handle.0, overlapped, &mut moved, 0) != 0).then_some(moved)
        }
    }

    fn overlapped(&self) -> OVERLAPPED {
        // SAFETY: plain data; the event is reset before each transfer.
        unsafe {
            ResetEvent(self.event.0);
            let mut overlapped: OVERLAPPED = std::mem::zeroed();
            overlapped.hEvent = self.event.0;
            overlapped
        }
    }
}

fn padded(report: &[u8], length: u16) -> Vec<u8> {
    let mut full = report.to_vec();
    full.resize(length as usize, 0);
    full
}

impl Port for HidPort {
    fn caps(&self) -> Caps {
        self.caps
    }

    fn write(&mut self, report: &[u8]) -> bool {
        self.write_with_timeout(report, Duration::from_millis(400))
    }

    fn write_with_timeout(&mut self, report: &[u8], timeout: Duration) -> bool {
        if timeout.is_zero() || self.caps.output == 0 || report.len() > self.caps.output as usize {
            return false;
        }
        let data = padded(report, self.caps.output);
        let mut overlapped = self.overlapped();
        // SAFETY: `finish` does not return while Windows still uses the buffer.
        let started = unsafe { WriteFile(self.handle.0, data.as_ptr().cast(), data.len() as u32, null_mut(), &mut overlapped) };
        self.finish(&mut overlapped, started, timeout).is_some()
    }

    fn set_output(&mut self, report: &[u8]) -> bool {
        if report.len() > self.caps.output as usize {
            return false;
        }
        let data = padded(report, self.caps.output);
        // SAFETY: buffer and length match.
        unsafe { HidD_SetOutputReport(self.handle.0, data.as_ptr().cast(), data.len() as u32) != 0 }
    }

    fn read(&mut self, timeout: Duration) -> Option<Vec<u8>> {
        if self.caps.input == 0 {
            return None;
        }
        let mut data = vec![0u8; self.caps.input as usize];
        let mut overlapped = self.overlapped();
        // SAFETY: `finish` does not return while Windows still uses the buffer.
        let started =
            unsafe { ReadFile(self.handle.0, data.as_mut_ptr().cast(), data.len() as u32, null_mut(), &mut overlapped) };
        let length = self.finish(&mut overlapped, started, timeout)?;
        data.truncate(length as usize);
        (!data.is_empty()).then_some(data)
    }

    fn get_input(&mut self, id: u8) -> Option<Vec<u8>> {
        let mut data = vec![0u8; self.caps.input as usize];
        *data.first_mut()? = id;
        // SAFETY: buffer and length match.
        unsafe { HidD_GetInputReport(self.handle.0, data.as_mut_ptr().cast(), data.len() as u32) != 0 }.then_some(data)
    }

    fn set_feature(&mut self, report: &[u8]) -> bool {
        if report.len() > self.caps.feature as usize {
            return false;
        }
        let data = padded(report, self.caps.feature);
        // SAFETY: buffer and length match.
        unsafe { HidD_SetFeature(self.handle.0, data.as_ptr().cast(), data.len() as u32) != 0 }
    }

    fn get_feature(&mut self, id: u8) -> Option<Vec<u8>> {
        self.get_short_feature(id, self.caps.feature)
    }

    fn query_feature(&mut self, request: &[u8], delay: Duration, budget: Duration) -> Option<Vec<u8>> {
        // hidclass.h: HID_IN_CTL_CODE(100) and HID_OUT_CTL_CODE(100).
        const SET: u32 = (11 << 16) | (100 << 2) | 1;
        const GET: u32 = (11 << 16) | (100 << 2) | 2;
        let start = Instant::now();
        let size = self.caps.feature;
        if request.is_empty() || request.len() > size as usize || budget <= delay {
            return None;
        }
        let data = padded(request, size);
        let mut op = self.overlapped();
        // SAFETY: both buffers include the report ID and stay alive through finish,
        // which also waits for cancellation before the OVERLAPPED goes out of scope.
        let sent =
            unsafe { DeviceIoControl(self.handle.0, SET, data.as_ptr().cast(), size.into(), null_mut(), 0, null_mut(), &mut op) };
        self.finish(&mut op, sent, budget - delay)?;
        if start.elapsed() + delay >= budget {
            return None;
        }
        self.pause(delay);
        let mut reply = vec![0; size as usize];
        reply[0] = request[0];
        let mut op = self.overlapped();
        let left = budget.checked_sub(start.elapsed())?;
        // SAFETY: the initialized output buffer supplies the ID to HIDCLASS and
        // remains exclusively available for the transfer until finish returns.
        let received = unsafe {
            DeviceIoControl(self.handle.0, GET, null(), 0, reply.as_mut_ptr().cast(), size.into(), null_mut(), &mut op)
        };
        self.finish(&mut op, received, left)?;
        Some(reply)
    }

    fn get_short_feature(&mut self, id: u8, length: u16) -> Option<Vec<u8>> {
        let mut data = vec![0u8; length as usize];
        *data.first_mut()? = id;
        // SAFETY: buffer and length match.
        unsafe { HidD_GetFeature(self.handle.0, data.as_mut_ptr().cast(), data.len() as u32) != 0 }.then_some(data)
    }

    fn battery(&mut self, field: &BatteryField) -> Option<(i32, bool)> {
        let report = if field.feature { self.get_feature(field.report) } else { self.get_input(field.report) }?;
        // SAFETY: valid handle, and the preparsed data is freed after its last use.
        unsafe {
            let mut parsed: PHIDP_PREPARSED_DATA = std::mem::zeroed();
            if HidD_GetPreparsedData(self.handle.0, &mut parsed) == 0 {
                return None;
            }
            let value = battery_value(parsed, field, &report);
            HidD_FreePreparsedData(parsed);
            value
        }
    }

    fn flush(&mut self) {
        // SAFETY: valid handle.
        unsafe { HidD_FlushQueue(self.handle.0) };
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

const _: fn(&str) -> Vec<u16> = wide;

#[cfg(test)]
pub mod fake {
    //! A device made of a script: what it must be asked and what it answers.

    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    /// One step of the conversation with a device.
    #[derive(Clone, Debug)]
    pub enum Step {
        /// The driver must write an output report that starts with these bytes.
        Write(Vec<u8>),
        /// The driver must send a feature report that starts with these bytes.
        SetFeature(Vec<u8>),
        /// The device sends this input report.
        Input(Vec<u8>),
        /// The device answers a feature request with this report.
        Feature(Vec<u8>),
        /// The device stays quiet: the next read or feature request fails.
        Silence,
        /// The driver must ask who made the device, and this is the answer.
        Maker(&'static str),
    }

    /// What is left of the conversation, shared by all the ports of a device.
    #[derive(Clone, Debug)]
    pub struct Script(Arc<Mutex<VecDeque<Step>>>, Option<Arc<Mutex<Noise>>>);

    impl Script {
        pub fn port(&self, device: &HidDevice, caps: Caps) -> Box<dyn Port> {
            match &self.1 {
                Some(noise) => Box::new(NoisyPort { caps, noise: noise.clone() }),
                None => Box::new(FakePort { caps, steps: self.0.clone(), id: (device.vendor, device.product) }),
            }
        }

        /// The name in the next step, if that is what comes now.
        pub fn maker(&self) -> Option<String> {
            if let Some(noise) = &self.1 {
                let mut noise = noise.lock().unwrap();
                return [None, Some("Compx"), Some("CX"), Some("")][noise.random(4)].map(str::to_string);
            }
            let mut steps = self.0.lock().unwrap();
            let Some(Step::Maker(name)) = steps.front().cloned() else { return None };
            steps.pop_front();
            Some(name.to_string())
        }

        /// Steps the driver never got to.
        pub fn left(&self) -> usize {
            self.0.lock().unwrap().len()
        }
    }

    /// Full scripted exchanges for ASKED. Random input seldom reaches later parts of a handshake.
    pub static SCRIPTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    struct FakePort {
        id: (u16, u16),
        caps: Caps,
        steps: Arc<Mutex<VecDeque<Step>>>,
    }

    impl FakePort {
        fn record(&self, action: &str, data: &[u8], length: u16) {
            if std::env::var_os("ASKED").is_none() {
                return;
            }
            let (vid, pid) = self.id;
            let Caps { page, usage, .. } = self.caps;
            let bytes = padded(data, length).iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
            let line = format!("{vid:04x}:{pid:04x}\t{action}\t{page:04x}:{usage:04x}\t{bytes}");
            SCRIPTED.lock().unwrap_or_else(PoisonError::into_inner).push(line);
        }

        fn sent(&mut self, report: &[u8], feature: bool, length: u16) -> bool {
            assert!(report.len() <= length as usize, "report of {} bytes in a collection of {length}", report.len());
            let mut steps = self.steps.lock().unwrap();
            // Answers nobody waited for are lost, as in a real device after a flush.
            while matches!(steps.front(), Some(Step::Input(_) | Step::Feature(_) | Step::Silence)) {
                steps.pop_front();
            }
            match steps.pop_front() {
                Some(Step::Write(expected)) if !feature => assert_eq!(&report[..expected.len()], expected, "wrong output report"),
                Some(Step::SetFeature(expected)) if feature => {
                    assert_eq!(&report[..expected.len()], expected, "wrong feature report")
                }
                other => panic!("unexpected report {report:02x?}, the script had {other:02x?}"),
            }
            true
        }

        fn next(&mut self, length: u16, wanted: fn(Step) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
            let mut steps = self.steps.lock().unwrap();
            if matches!(steps.front(), Some(Step::Write(_) | Step::SetFeature(_) | Step::Maker(_))) {
                return None;
            }
            let mut data = wanted(steps.pop_front()?)?;
            assert!(data.len() <= length as usize, "answer of {} bytes in a collection of {length}", data.len());
            data.resize(length as usize, 0);
            Some(data)
        }
    }

    impl Port for FakePort {
        fn caps(&self) -> Caps {
            self.caps
        }
        fn write(&mut self, report: &[u8]) -> bool {
            self.record("write", report, self.caps.output);
            self.sent(report, false, self.caps.output)
        }
        fn set_output(&mut self, report: &[u8]) -> bool {
            self.record("set output", report, self.caps.output);
            self.sent(report, false, self.caps.output)
        }
        fn read(&mut self, _: Duration) -> Option<Vec<u8>> {
            self.next(self.caps.input, |s| if let Step::Input(data) = s { Some(data) } else { None })
        }
        fn get_input(&mut self, id: u8) -> Option<Vec<u8>> {
            self.record("get input", &[id], self.caps.input);
            self.next(self.caps.input, |s| if let Step::Input(data) = s { Some(data) } else { None })
        }
        fn set_feature(&mut self, report: &[u8]) -> bool {
            self.record("set feature", report, self.caps.feature);
            self.sent(report, true, self.caps.feature)
        }
        fn get_feature(&mut self, id: u8) -> Option<Vec<u8>> {
            self.get_short_feature(id, self.caps.feature)
        }
        fn get_short_feature(&mut self, id: u8, length: u16) -> Option<Vec<u8>> {
            self.record("get feature", &[id], length);
            self.next(self.caps.feature, |s| if let Step::Feature(data) = s { Some(data) } else { None })
        }
        /// The fake keeps the level in byte 1 and the charging mark in byte 2.
        fn battery(&mut self, field: &BatteryField) -> Option<(i32, bool)> {
            let report = if field.feature { self.get_feature(field.report) } else { self.get_input(field.report) }?;
            Some((*report.get(1)? as i32, report.get(2) == Some(&1)))
        }
        fn flush(&mut self) {}
        fn pause(&mut self, _: Duration) {}
    }

    /// Bytes as people write them down: "13 05 01".
    pub fn hex(text: &str) -> Vec<u8> {
        text.split_whitespace().map(|byte| u8::from_str_radix(byte, 16).unwrap()).collect()
    }

    /// Device with one collection that follows `steps`.
    pub fn device(vendor: u16, product: u16, caps: Caps, steps: &[Step]) -> HidDevice {
        device_with(vendor, product, &[caps], steps)
    }

    /// Device with several collections that share one script.
    pub fn device_with(vendor: u16, product: u16, all: &[Caps], steps: &[Step]) -> HidDevice {
        HidDevice {
            vendor,
            product,
            release: 0,
            bus: Bus::Usb,
            label: String::new(),
            place: 0,
            collections: all
                .iter()
                .map(|caps| Collection { caps: *caps, interface: None, battery: None, path: Vec::new() })
                .collect(),
            fake: Some(Script(Arc::new(Mutex::new(steps.iter().cloned().collect())), None)),
        }
    }

    /// Every device that a test has opened and what it was going to say.
    pub static SEEN: Mutex<Vec<(HidDevice, Vec<Vec<u8>>)>> = Mutex::new(Vec::new());

    pub fn note(device: &HidDevice) {
        let Some(Script(steps, None)) = &device.fake else { return };
        let steps = steps.lock().unwrap();
        let answers = steps.iter().filter_map(|s| if let Step::Input(a) | Step::Feature(a) = s { Some(a.clone()) } else { None });
        SEEN.lock().unwrap().push((device.clone(), answers.collect()));
    }

    /// The same device, but now it takes everything and answers anything: what it is known to say,
    /// in any order and with mistakes, an echo of the question, or rubbish.
    pub fn noisy(device: &HidDevice, answers: &[Vec<u8>], seed: u64) -> (HidDevice, Arc<Mutex<Noise>>) {
        let noise =
            Noise { seed: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1, left: 60, answers: answers.to_vec(), sent: Vec::new() };
        let noise = Arc::new(Mutex::new(noise));
        let fake = Some(Script(Arc::default(), Some(noise.clone())));
        (HidDevice { place: seed as u32, fake, ..device.clone() }, noise)
    }

    #[derive(Debug)]
    pub struct Noise {
        seed: u64,
        /// After this many answers it stays quiet.
        left: u32,
        answers: Vec<Vec<u8>>,
        /// How each question was sent, to which collection, and its bytes.
        pub sent: Vec<(&'static str, Caps, Vec<u8>)>,
    }

    impl Noise {
        fn random(&mut self, below: usize) -> usize {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            (self.seed >> 11) as usize % below.max(1)
        }

        fn byte(&mut self) -> u8 {
            match self.random(4) {
                0 => 0,
                1 => self.random(256) as u8,
                _ => self.random(101) as u8,
            }
        }

        /// Windows always gives a feature report whole, and an input report can be shorter.
        fn report(&mut self, length: u16, whole: bool) -> Option<Vec<u8>> {
            self.left = self.left.checked_sub(1)?;
            let length = length as usize;
            let mut data = match self.random(8) {
                0 => return None,
                1 => vec![[0, 0xff][self.random(2)]; length],
                2 => (0..length).map(|_| self.byte()).collect(),
                3 | 4 if !self.sent.is_empty() => {
                    let kept = self.random(9);
                    let mut data = self.sent[self.sent.len() - 1].2.clone();
                    data.truncate(kept);
                    data.extend((0..length).map(|_| self.byte()));
                    data
                }
                _ if self.answers.is_empty() => return None,
                _ => {
                    let which = self.random(self.answers.len());
                    let mut data = self.answers[which].clone();
                    for _ in 0..self.random(4) {
                        let at = self.random(data.len());
                        let byte = self.byte();
                        data.get_mut(at).into_iter().for_each(|b| *b = byte);
                    }
                    data
                }
            };
            data.resize(length, 0);
            if !whole && self.random(4) == 0 {
                data.truncate(self.random(length + 1));
            }
            Some(data)
        }
    }

    struct NoisyPort {
        caps: Caps,
        noise: Arc<Mutex<Noise>>,
    }

    impl NoisyPort {
        fn sent(&mut self, how: &'static str, report: &[u8], length: u16) -> bool {
            assert!(report.len() <= length as usize, "report of {} bytes in a collection of {length}", report.len());
            let mut noise = self.noise.lock().unwrap();
            noise.sent.push((how, self.caps, report.to_vec()));
            noise.random(12) > 0
        }
    }

    impl Port for NoisyPort {
        fn caps(&self) -> Caps {
            self.caps
        }
        fn write(&mut self, report: &[u8]) -> bool {
            self.sent("write", report, self.caps.output)
        }
        fn set_output(&mut self, report: &[u8]) -> bool {
            self.sent("set output", report, self.caps.output)
        }
        fn read(&mut self, _: Duration) -> Option<Vec<u8>> {
            self.noise.lock().unwrap().report(self.caps.input, false)
        }
        fn get_input(&mut self, id: u8) -> Option<Vec<u8>> {
            self.noise.lock().unwrap().sent.push(("get input", self.caps, vec![id]));
            self.noise.lock().unwrap().report(self.caps.input, true)
        }
        fn set_feature(&mut self, report: &[u8]) -> bool {
            self.sent("set feature", report, self.caps.feature)
        }
        fn get_feature(&mut self, id: u8) -> Option<Vec<u8>> {
            self.get_short_feature(id, self.caps.feature)
        }
        fn get_short_feature(&mut self, id: u8, length: u16) -> Option<Vec<u8>> {
            self.noise.lock().unwrap().sent.push(("get feature", self.caps, vec![id]));
            self.noise.lock().unwrap().report(length, true)
        }
        fn battery(&mut self, _: &BatteryField) -> Option<(i32, bool)> {
            let mut noise = self.noise.lock().unwrap();
            let value = [0, 1, -1, i32::MIN, i32::MAX, 50, 100, 255][noise.random(8)];
            (noise.random(4) > 0).then_some((value, value == 50))
        }
        fn flush(&mut self) {}
        fn pause(&mut self, _: Duration) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_interface_number() {
        assert_eq!(interface_number(r"\\?\hid#vid_046d&pid_0afe&mi_03&col02#8&1"), Some(3));
        assert_eq!(interface_number(r"\\?\hid#vid_046d&pid_c231#1"), None);
    }

    /// What Windows makes out of the description of a device whose input report 3 has a battery
    /// strength from 0 to 200 in byte 1 and the charging mark of the battery page in byte 2. The
    /// layout is the one that hidapi found out (`windows/hidapi_descriptor_reconstruct.h`).
    fn parsed_description() -> Vec<u32> {
        fn words(values: &[u16]) -> Vec<u8> {
            values.iter().flat_map(|v| v.to_le_bytes()).collect()
        }
        fn field(page: u16, usage: u16, byte: u16, bits: u16, button: bool, limits: [u16; 2]) -> Vec<u8> {
            let mut data =
                words(&[page, 0x0003, bits, 1, byte, bits, 2, 0, byte + 1, 0, 0x0c, 1, if button { 12 } else { 8 }, 0]);
            data.extend([0; 32]);
            data.extend(words(&[usage, usage, 0, 0, 0, 0, byte - 1, byte - 1]));
            data.extend(words(if button { &[] } else { &[0, 0] }));
            data.extend(words(&[limits[0], 0, limits[1], 0]));
            data.resize(104, 0);
            data
        }
        let fields = [field(0x06, 0x20, 1, 8, false, [0, 200]), field(0x85, 0x44, 2, 1, true, [0, 1])].concat();
        // The collection, then where each of its input, output and feature reports begins.
        let head = words(&[1, 0x0c, 0, 0, 0, 2, 2, 3, 2, 0, 2, 0, 2, 0, 2, 0, fields.len() as u16, 1]);
        let inner = words(&[1, 0x0c, 0, 0, 0, 0, 1, 0]);
        let data = [b"HidP KDR".to_vec(), head, fields, inner].concat();
        data.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    #[test]
    fn windows_finds_a_standard_battery_level() {
        let data = parsed_description();
        let parsed = data.as_ptr() as PHIDP_PREPARSED_DATA;
        let field = battery_field(parsed).unwrap();
        assert_eq!(field, BatteryField { page: 0x06, usage: 0x20, report: 3, feature: false, range: (0, 200), link: 0 });
        assert_eq!(battery_value(parsed, &field, &[3, 150, 0]), Some((150, false)));
        assert_eq!(battery_value(parsed, &field, &[3, 80, 1]), Some((80, true)));
        assert_eq!(battery_value(parsed, &field, &[4, 80, 1]), None); // another report
    }

    #[test]
    fn listing_devices_does_not_fail() {
        for device in devices() {
            assert!(!device.collections.is_empty());
        }
    }
}
