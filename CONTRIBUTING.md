# Helping AnyBattery

You can write in English or in Spanish.

## My device is missing

Open **Settings → Devices → Create report** and paste the result in a
[new issue](https://github.com/zbrou/AnyBattery/issues/new?template=device.yml). The report says
which devices are connected and how they talk. It has no serial numbers, no bluetooth names and
nothing about you.

The most useful thing you can add is what the brand's own program says at that moment: "Redragon
software shows 80 %, not charging".

## Working on the code

You need [Rust](https://rustup.rs) and the Microsoft C++ build tools, which the Rust installer offers.

    cargo run                       run it
    cargo test                      no test talks to a real device
    cargo test -- --include-ignored --test-threads=1
                                    the same, and sends wrong answers to every driver
    cargo fmt                       GitHub rejects code that is not formatted
    cargo clippy --all-targets      and code with warnings
    cargo run --example list        your devices and the driver of each one, without asking them anything
    cargo run --example list -- read    the same, and asks for the battery

To see the panel with made-up devices, set the variable `DEMO` to `1` before `cargo run`.

GitHub checks and builds everything with the version of Rust that `.github/workflows/build.yml` says.

After adding devices, `python assets/devices.py` writes the list of models again.

    src/hid.rs          find HID devices and talk to them
    src/drivers/        one file per brand, or per platform shared by several brands
    src/system.rs       batteries Windows already knows: bluetooth and laptops
    src/scan.rs         one round of questions to everything
    src/ui/             what the panel looks like, drawn from scratch each time
    src/gfx/            shapes and text on a bitmap
    src/shell/          the window, the icon next to the clock, menus and options
    src/i18n.rs         every text, in every language

## Adding a device

Most of the time the device talks like another one that is already there. Then it is one line in
the table of that driver.

If it does not, a driver is two functions: one that recognises the device, and one that asks it.
This is a complete one:

```rust
use super::{Driver, id};
use crate::hid::{self, Access, HidDevice};
use crate::model::{Kind, Reading};
use std::time::Duration;

pub const DRIVER: Driver = Driver { name: "example", supports, read };

/// Only looks at what Windows already knows. It must not talk to the device.
fn supports(device: &HidDevice) -> bool {
    device.is(0x1234, 0xabcd) && device.has(|c| c.caps.page == 0xff00 && c.caps.output == 65)
}

fn read(device: &HidDevice) -> Vec<Reading> {
    // Without a level it is shown as off.
    let reading = Reading::new(id(device), "Example Headset", Kind::Headset);
    let Some(mut port) = device.open(Access::Talk, |c| c.caps.page == 0xff00) else { return vec![reading] };
    // Byte 0 is always the report ID. Take only the answer to this question.
    let answer = hid::ask(&mut *port, &[0x00, 0x20, 0x01], Duration::from_millis(300), |r| match r {
        [_, 0x20, 0x01, level, charging, ..] => Some((*level, *charging == 1)),
        _ => None,
    });
    match answer {
        Some((level, charging)) => vec![reading.level(level).charging(charging)],
        None => vec![reading],
    }
}
```

Its test is a conversation with a pretend device. Use real bytes if you have them:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{
        Caps,
        fake::{self, Step::*},
    };

    #[test]
    fn reads_the_level() {
        let caps = Caps { page: 0xff00, usage: 1, input: 65, output: 65, feature: 0 };
        let talk = [Write(vec![0x00, 0x20, 0x01]), Input(vec![0x00, 0x20, 0x01, 80, 0])];
        assert_eq!(read(&fake::device(0x1234, 0xabcd, caps, &talk))[0].level, Some(80));
    }
}
```

Then add the file to `DRIVERS` in `src/drivers/mod.rs`, where the rules every driver follows are
written down. The three that matter most:

- **Only ask.** Nothing that changes how the device works, not even for a moment.
- **Never panic.** A mistake in one driver must not close the program: no `unwrap`, no `[5]` without knowing the length.
- **Say where it comes from.** Put a link to the document, the code or the capture that shows the protocol.

What you send is published under the same [licence](LICENSE) as the rest: free to use, change and share
with credit, and not for sale.

## Adding a language

Copy one of the blocks at the end of `src/i18n.rs`, translate it and add it to the list at the
beginning. The compiler tells you if a text is missing, and the tests check that nothing overlaps.

## Publishing a version

Change the version in `Cargo.toml`, run `cargo check` so that `Cargo.lock` gets it too, commit both files
and push a tag such as `v1.2.0`. GitHub builds the installers and publishes them.
