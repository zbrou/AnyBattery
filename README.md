<div align="center">

<img src="assets/logo.png" width="104" alt="">

# AnyBattery

**See the battery of your wireless mouse, keyboard, headset and controller next to the Windows clock.**<br>
Without G HUB, Synapse, iCUE, GG, Armoury Crate or any other program from the brand.

[**Download**](https://github.com/zbrou/AnyBattery/releases/latest) · [Supported devices](#supported-devices) · [Web page](https://zbrou.github.io/AnyBattery/) · [Español](README.es.md)

<img src="docs/images/panel-en.png" width="470" alt="The AnyBattery panel: the battery of the mouse, the headset and the keyboard, and the hours they have left">

</div>

- **All brands in one panel.** It asks each device the way its own program does.
- **Tiny.** One file of less than a megabyte that uses about 2 MB of memory while it waits.
- **It only asks.** It never touches lighting, profiles or DPI.
- **Yours to dress up.** It starts with the look and the colour of your Windows. Six styles, nine themes, four icons, four sizes. Hide a device with its eye, or give it another name.
- **It warns you** when a battery is low and, if you want, when it is full.
- **It learns** how long each battery lasts with your own use.
- **No internet, no account, no telemetry.** Spanish, English, Portuguese, French, German and Italian.

## Install

| | File | |
| --- | --- | --- |
| **Installer** | `AnyBattery-x64.msi` | Adds it to Start and starts it with Windows. No administrator rights. |
| **Portable** | `AnyBattery-x64-portable.exe` | Runs from any folder. With an empty `settings.ini` next to it, it keeps its options there. |

There is a version of each for computers with an ARM processor, with `Arm64` in the name. It needs Windows 10 (1809) or later.

Windows may say that it **protected your PC**: the program is new and has no paid certificate. Press **More info → Run anyway**.
If you want proof that a file was built by GitHub from this code, run `gh attestation verify AnyBattery-x64.msi --repo zbrou/AnyBattery`.

The first time, it asks if you want it always in view, next to the clock. On Windows 10, drag the icon there
from the **˄** arrow of the taskbar.

## Styles and settings

<img src="docs/images/styles-en.png" alt="The six styles: bars, rings, batteries, fill, numbers and compact">

These are the six of them with the dark theme of Windows. There are light and coloured themes too.

<img src="docs/images/settings-en.png" alt="Settings: start with Windows and alerts, the devices with an eye to hide each one, and the look">

## Supported devices

| Brand | Headsets | Mice and keyboards |
| --- | --- | --- |
| **Logitech** | G733, G535, G533, G930, G933, G935, G522, G321, PRO X, ASTRO A20 X, A30, A50 | G and MX: any mouse or keyboard on a Unifying, Bolt or LIGHTSPEED receiver |
| **Razer** | BlackShark V2 HyperSpeed, V3, V3 Pro, Kraken V4, Barracuda X, Hammerhead V3, Nari | Viper, DeathAdder, Basilisk, Naga, BlackWidow, DeathStalker, Pro Type |
| **SteelSeries** | Arctis 1, 7, 7+, 9, Pro, Nova 3, 4, 5, 7, Pro, Elite, GameBuds | Aerox 3, 5, 9, Prime, Rival, Apex Pro TKL, Mini |
| **Corsair** | VOID, HS55, HS70, HS80, Virtuoso | M65, M75, Dark Core, Scimitar, Ironclaw, Harpoon, Katar, Sabre, K57, K63, K65, K70, K100 |
| **HyperX** | Cloud II, III, Alpha, Flight, Stinger, MIX 2 | Pulsefire Dart, Haste 2, Fuse |
| **ASUS** | ROG Delta II, Delta S, Pelta, Cetra, Strix Go, TUF H3 | ROG Harpe, Keris, Gladius, Chakram, Spatha, Azoth, Falchion, Strix Scope II, TUF M4 |
| **Glorious** | GHS | Model O, O-, D, D-, I, O 2, D 2, I 2, PRO |
| **Redragon** |  | M719 Invader Pro, M801P Sniper Pro, M916 PRO 4K, M933, K1NG M999, Horus Pro, K707 |
| **And more** | JBL Quantum, Turtle Beach Stealth, Sony INZONE and PULSE, Audeze, Alienware, MSI, Jabra, Skullcandy, EPOS | Attack Shark, Pulsar, LAMZU, G-Wolves, WLmouse, VGN, VXE, ATK, Ninjutso, Endgame Gear, Finalmouse, ZOWIE, VAXEE, Darmoshark, Rapoo, DAREU, Cooler Master, Lenovo Legion, Delux, Inphic, FNATIC, Genesis, HUAWEI, Philips Evnia; keyboards AULA, AJAZZ, Akko, MonsGeek, Epomaker, MCHOSE, CHERRY, LEOBOG, Royal Kludge, Lofree |

**Controllers:** Xbox, DualSense, DualShock 4, Switch Pro, Joy-Con, Steam Controller, 8BitDo, GameSir, Flydigi and BEITONG.<br>
**Bluetooth:** any device, of any brand, whose battery Windows knows. Laptops too.

The [full list](DEVICES.md) has more than 900 models of over 100 brands. We have tried it on real hardware with a Razer Viper V3 Pro and a Logitech G733; the rest is written from documentation, captures and other open projects, and is tested against those recorded conversations. If yours fails, say so and it will be fixed.

Keychron keyboards with their original firmware only give their level over Bluetooth.

A level with **≈** is worked out from the voltage of the battery, or from a device that only knows a few steps.

**Is yours missing?** Open **Settings → Devices → Create report** and paste it in a [new issue](https://github.com/zbrou/AnyBattery/issues/new?template=device.yml). If you know a bit of code, [adding a device](CONTRIBUTING.md#adding-a-device) is often one line.

## How it treats your devices

Other programs of this kind have kept screens on, keyboards awake and controllers out of games. AnyBattery follows these rules:

- It asks every five minutes. You can change it, or have it ask only when you open the panel.
- It never asks while you are away from the computer, so the screen turns off and the keyboard goes to sleep as always.
- It does not ask hidden devices anything, unless they share a receiver with others.
- It does not send anything that changes how a device works. PlayStation controllers on bluetooth are only listened to.
- Models that react badly to the question are left out, even if their level could be read.

## Questions

**Do I need the program of the brand?** No. If you have it, both can run at the same time.

**Why does the level differ a little from the official program?** Some devices only give their voltage, and each program turns it into a percentage in its own way.

**It says "Off or asleep".** The receiver is there, but the device does not answer. Move the mouse or turn the headset on.

**Where are the options?** In `%APPDATA%\AnyBattery\settings.ini`. Uninstalling deletes them.

## Build it

With [Rust](https://rustup.rs) installed:

    cargo build --release
    powershell -ExecutionPolicy Bypass -File packaging/msi.ps1 -Program target/release/AnyBattery.exe -Out AnyBattery-x64.msi

The only dependency is [`windows-sys`](https://crates.io/crates/windows-sys), Microsoft's own declarations of the Windows API. [CONTRIBUTING.md](CONTRIBUTING.md) explains the code.

## Thanks

To the people who worked out how these devices talk and shared it: [OpenRazer](https://github.com/openrazer/openrazer), [Solaar](https://github.com/pwr-Solaar/Solaar), [HeadsetControl](https://github.com/Sapd/HeadsetControl), [rivalcfg](https://github.com/flozz/rivalcfg), [OpenLinkHub](https://github.com/jurkovic-nikola/OpenLinkHub), [ckb-next](https://github.com/ckb-next/ckb-next), [g-helper](https://github.com/seerge/g-helper), [SDL](https://github.com/libsdl-org/SDL), [Arctis Sound Manager](https://github.com/loteran/Arctis-Sound-Manager), [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor), [HaloBattery](https://github.com/HeyOkay/HaloBattery), [BatteryTray](https://github.com/qu1ncky/BatteryTray), [battery-hub](https://github.com/battery-hub/battery-hub) and many more. The code of AnyBattery is its own; the knowledge is theirs. Each driver says where its facts come from.

## Licence

AnyBattery is free and anyone can read its code. You can use it, change it and share it, as long as you say that it comes from [AnyBattery](https://github.com/zbrou/AnyBattery), by zbrou. **You cannot sell it**, changed or not. The exact terms are in [LICENSE](LICENSE): Apache 2.0 with the [Commons Clause](https://commonsclause.com).

AnyBattery is not related to any of the brands. Their names belong to their owners and are only used to say what works.
