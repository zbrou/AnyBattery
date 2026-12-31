//! Start with Windows, for this user only.

use crate::brand;
use crate::win::registry;

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// Where the Task Manager writes down what the user switched off.
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";

/// Argument that keeps the panel closed at the start.
pub const QUIET: &str = "/background";

pub fn enabled() -> bool {
    let present = registry::text(RUN, brand::STARTUP).is_some_and(|command| !command.is_empty());
    // An odd first byte means disabled from the Task Manager or from Settings.
    let switched_off = registry::bytes(APPROVED, brand::STARTUP).and_then(|v| v.first().copied()).is_some_and(|b| b & 1 == 1);
    present && !switched_off
}

pub fn set(enable: bool) -> bool {
    if !enable {
        return registry::remove(RUN, brand::STARTUP);
    }
    let Some(command) = command() else { return false };
    registry::remove(APPROVED, brand::STARTUP);
    registry::set_text(RUN, brand::STARTUP, &command)
}

/// If the program that starts with Windows is no longer there, start this one instead.
pub fn repair() {
    let Some(old) = registry::text(RUN, brand::STARTUP) else { return };
    let path = old.trim_start_matches('"').split('"').next().unwrap_or_default();
    if !std::path::Path::new(path).is_file()
        && let Some(new) = command()
    {
        registry::set_text(RUN, brand::STARTUP, &new);
    }
}

fn command() -> Option<String> {
    let program = std::env::current_exe().ok()?;
    Some(format!("\"{}\" {QUIET}", program.to_str()?))
}
