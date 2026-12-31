//! Small safe helpers around the Windows API.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;

/// UTF-16 with the final zero Windows expects.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Text up to the first zero.
pub fn narrow(units: &[u16]) -> String {
    let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Copy text into a fixed Windows buffer, cut at a character boundary if needed.
pub fn copy_to(buffer: &mut [u16], text: &str) {
    buffer.fill(0);
    let mut used = 0;
    for c in text.chars() {
        let mut pair = [0u16; 2];
        let units = c.encode_utf16(&mut pair);
        if used + units.len() >= buffer.len() {
            break;
        }
        buffer[used..used + units.len()].copy_from_slice(units);
        used += units.len();
    }
}

/// Seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Closes a handle when it goes out of scope.
pub struct Owned(pub HANDLE);

// SAFETY: kernel handles can be used from any thread.
unsafe impl Send for Owned {}

impl Owned {
    pub fn valid(handle: HANDLE) -> Option<Self> {
        (!handle.is_null() && handle != INVALID_HANDLE_VALUE).then_some(Owned(handle))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: we own it.
        unsafe { CloseHandle(self.0) };
    }
}

/// Values of the current user in the registry.
pub mod registry {
    use super::*;

    pub fn number(key: &str, name: &str) -> Option<u32> {
        let mut value = 0u32;
        let mut size = 4u32;
        // SAFETY: the buffer is four bytes, as `size` says.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(key).as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&raw mut value).cast(),
                &mut size,
            )
        };
        (status == ERROR_SUCCESS).then_some(value)
    }

    pub fn bytes(key: &str, name: &str) -> Option<Vec<u8>> {
        read(key, name, RRF_RT_REG_BINARY)
    }

    pub fn text(key: &str, name: &str) -> Option<String> {
        let raw = read(key, name, RRF_RT_REG_SZ)?;
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        Some(narrow(&units))
    }

    fn read(key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
        let (key, name) = (wide(key), wide(name));
        let mut size = 0u32;
        // SAFETY: first call asks for the size, second one gets a buffer of that size.
        unsafe {
            if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), kind, null_mut(), null_mut(), &mut size)
                != ERROR_SUCCESS
            {
                return None;
            }
            let mut data = vec![0u8; size as usize];
            let status = RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                kind,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut size,
            );
            data.truncate(size as usize);
            (status == ERROR_SUCCESS).then_some(data)
        }
    }

    pub fn set_text(key: &str, name: &str, value: &str) -> bool {
        let data = wide(value);
        // SAFETY: the size covers the text and its final zero.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(key).as_ptr(),
                wide(name).as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            ) == ERROR_SUCCESS
        }
    }

    pub fn set_number(key: &str, name: &str, value: u32) -> bool {
        // SAFETY: the value is four bytes long.
        unsafe {
            let data = (&raw const value).cast();
            RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_DWORD, data, 4) == ERROR_SUCCESS
        }
    }

    /// Names of the keys inside one.
    pub fn keys(key: &str) -> Vec<String> {
        let mut names = Vec::new();
        // A name has 255 characters at most.
        let mut name = [0u16; 256];
        // SAFETY: the size is the one of the buffer, and what is opened is closed.
        unsafe {
            let mut open = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, wide(key).as_ptr(), 0, KEY_ENUMERATE_SUB_KEYS, &mut open) != ERROR_SUCCESS {
                return names;
            }
            loop {
                let (index, mut size) = (names.len() as u32, name.len() as u32);
                let (buffer, none) = (name.as_mut_ptr(), null_mut());
                if RegEnumKeyExW(open, index, buffer, &mut size, null(), none, null_mut(), null_mut()) != ERROR_SUCCESS {
                    break;
                }
                names.push(narrow(&name));
            }
            RegCloseKey(open);
        }
        names
    }

    pub fn remove(key: &str, name: &str) -> bool {
        // SAFETY: both names end in zero.
        let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
        status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND
    }
}

/// Address of a function that may be missing in this version of Windows.
pub fn optional_function(library: &str, name: &core::ffi::CStr) -> Option<unsafe extern "system" fn() -> isize> {
    use windows_sys::Win32::System::LibraryLoader::*;
    // SAFETY: both names end in zero. System libraries stay loaded.
    unsafe {
        let module = LoadLibraryExW(wide(library).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() { None } else { GetProcAddress(module, name.as_ptr().cast()) }
    }
}

/// Build number of Windows, for example 22631.
pub fn build() -> u32 {
    registry_machine_text("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "CurrentBuildNumber")
        .and_then(|t| t.parse().ok())
        .unwrap_or(0)
}

fn registry_machine_text(key: &str, name: &str) -> Option<String> {
    let mut data = [0u16; 128];
    let mut size = size_of_val(&data) as u32;
    // SAFETY: the size matches the buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (status == ERROR_SUCCESS).then(|| narrow(&data))
}

/// Short stable fingerprint. Used so that serial numbers never reach a file.
pub fn fingerprint(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |hash, byte| (hash ^ byte as u32).wrapping_mul(0x0100_0193))
}

const _: *const u8 = null();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_never_splits_a_character() {
        let mut buffer = [0xffffu16; 4];
        copy_to(&mut buffer, "ab😀");
        assert_eq!(narrow(&buffer), "ab");
        copy_to(&mut buffer, "a😀b");
        assert_eq!(narrow(&buffer), "a😀");
    }

    #[test]
    fn knows_this_windows() {
        assert!(build() > 10_000);
    }
}
