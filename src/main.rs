#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(anybattery::shell::run());
}
