//! Keep the icon next to the clock and not behind the arrow of the taskbar.
//!
//! Windows 11 has a switch for each icon (Settings > Personalization > Taskbar > Other system tray
//! icons). It keeps it in a key that it makes when it sees the icon for the first time, and a change
//! is noticed at once. Windows 10 has nothing like it: there the icon has to be dragged.

use super::tray::Tray;
use crate::win::registry;

const ICONS: &str = "Control Panel\\NotifyIconSettings";
const SWITCH: &str = "IsPromoted";

/// The keys of all the icons that this program has had.
fn ours() -> Vec<String> {
    let Some(program) = std::env::current_exe().ok().and_then(|p| Some(p.to_str()?.to_lowercase())) else { return Vec::new() };
    let keys = registry::keys(ICONS).into_iter().map(|key| format!("{ICONS}\\{key}"));
    keys.filter(|key| registry::text(key, "ExecutablePath").is_some_and(|path| same(&path.to_lowercase(), &program))).collect()
}

/// Windows writes a number instead of some folders: `{6d809377-..}\AnyBattery\AnyBattery.exe`.
fn same(path: &str, program: &str) -> bool {
    match path.strip_prefix('{').and_then(|path| path.split_once('}')) {
        Some((_, rest)) => rest.starts_with('\\') && program.ends_with(rest),
        None => path == program,
    }
}

/// Whether the icons that are there now are in view. Nothing if this Windows has no such switch.
pub fn enabled(tray: &Tray) -> Option<bool> {
    let mut there = ours().into_iter().filter(|key| registry::number(key, "UID").is_some_and(|n| tray.has(n))).peekable();
    there.peek()?;
    Some(there.all(|key| registry::number(&key, SWITCH) == Some(1)))
}

pub fn set(show: bool) -> bool {
    ours().iter().all(|key| registry::set_number(key, SWITCH, show.into()))
}

/// A new icon goes where the others are. One that somebody has moved stays where it is.
pub fn follow() {
    let ours: Vec<_> = ours().into_iter().map(|key| (registry::number(&key, SWITCH), key)).collect();
    if ours.iter().any(|(shown, _)| *shown == Some(1)) {
        for (_, new) in ours.iter().filter(|(shown, _)| shown.is_none()) {
            registry::set_number(new, SWITCH, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_own_icon() {
        let program = r"c:\program files\anybattery\anybattery.exe";
        assert!(same(program, program));
        assert!(same(r"{6d809377-6af0-444b-8957-a3773f02200e}\anybattery\anybattery.exe", program));
        assert!(!same(r"{6d809377-6af0-444b-8957-a3773f02200e}\other\anybattery.exe", program));
        assert!(!same(r"d:\anybattery.exe", program));
        assert!(!same("{6d809377-6af0-444b-8957-a3773f02200e}", program));
        assert!(!same("", program));
    }
}
