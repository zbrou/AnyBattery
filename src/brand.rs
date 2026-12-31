// Everything that changes if the program gets another name.

pub const NAME: &str = "AnyBattery";
pub const AUTHOR: &str = "zbrou";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Window class and single instance lock. Never reuse it in another program.
pub const CLASS: &str = "AnyBattery.Tray.4E1B";
/// Name of the entry that starts the program with Windows.
pub const STARTUP: &str = "AnyBattery";
pub const WEBSITE: &str = "https://github.com/zbrou/AnyBattery";
