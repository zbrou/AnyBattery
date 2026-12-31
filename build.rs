//! Puts the icon, the version and the manifest inside the program.
//!
//! It writes the compiled resource file directly, so building needs nothing but Rust
//! and the Microsoft linker.

mod brand {
    #![allow(dead_code)]
    include!("src/brand.rs");
}

use std::path::PathBuf;

const ICON: u16 = 3;
const GROUP_ICON: u16 = 14;
const VERSION: u16 = 16;
const MANIFEST: u16 = 24;
const NEUTRAL: u16 = 0;
const ENGLISH: u16 = 0x409;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/brand.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let mut file = Vec::new();
    resource(&mut file, 0, 0, NEUTRAL, &[]); // every resource file starts with an empty one
    icon(&mut file, &std::fs::read("assets/app.ico").expect("assets/app.ico"));
    resource(&mut file, VERSION, 1, ENGLISH, &version());
    resource(&mut file, MANIFEST, 1, ENGLISH, manifest().as_bytes());

    let path = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("resources.res");
    std::fs::write(&path, file).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

fn resource(file: &mut Vec<u8>, kind: u16, name: u16, language: u16, data: &[u8]) {
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(32u32.to_le_bytes()); // size of this header
    for value in [0xffff, kind, 0xffff, name, 0, 0, if kind == 0 { 0 } else { 0x1030 }, language, 0, 0, 0, 0] {
        file.extend(u16::to_le_bytes(value));
    }
    file.extend(data);
    align(file);
}

fn align(data: &mut Vec<u8>) {
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
}

/// An .ico file is a list of pictures. Windows wants each one as its own resource, and a list of them apart.
fn icon(file: &mut Vec<u8>, ico: &[u8]) {
    let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let count = ico[4] as usize;
    let mut list = ico[..6].to_vec();
    for index in 0..count {
        let entry = &ico[6 + index * 16..22 + index * 16];
        let (size, at) = (number(6 + index * 16 + 8), number(6 + index * 16 + 12));
        let id = index as u16 + 1;
        resource(file, ICON, id, ENGLISH, &ico[at..at + size]);
        list.extend(&entry[..12]);
        list.extend(id.to_le_bytes());
    }
    resource(file, GROUP_ICON, 1, ENGLISH, &list);
}

/// One node of the version tree: length, length of the value, whether it is text, name, value and children.
fn node(name: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut data = vec![0; 6];
    data.extend(name.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes));
    align(&mut data);
    data.extend(value);
    for child in children {
        align(&mut data);
        data.extend(child);
    }
    let length = data.len() as u16;
    let value_length = if text { value.len() / 2 } else { value.len() } as u16;
    data[0..2].copy_from_slice(&length.to_le_bytes());
    data[2..4].copy_from_slice(&value_length.to_le_bytes());
    data[4..6].copy_from_slice(&(text as u16).to_le_bytes());
    data
}

fn version() -> Vec<u8> {
    let parts: Vec<u32> = brand::VERSION.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    let (high, low) = (parts[0] << 16 | parts[1], parts[2] << 16);
    let fixed: Vec<u8> = [0xfeef_04bd, 0x1_0000, high, low, high, low, 0x3f, 0, 0x4_0004, 1, 0, 0, 0]
        .iter()
        .flat_map(|v: &u32| v.to_le_bytes())
        .collect();
    let text = |name: &str, value: &str| {
        let value: Vec<u8> = value.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect();
        node(name, true, &value, &[])
    };
    // Windows shows the description as the name of the program, also in notifications.
    let strings = [
        text("CompanyName", brand::AUTHOR),
        text("FileDescription", brand::NAME),
        text("FileVersion", brand::VERSION),
        text("InternalName", brand::NAME),
        text("LegalCopyright", &format!("© {} · Free, not for sale", brand::AUTHOR)),
        text("OriginalFilename", &format!("{}.exe", brand::NAME.replace(' ', ""))),
        text("ProductName", brand::NAME),
        text("ProductVersion", brand::VERSION),
    ];
    let table = node("040904B0", true, &[], &strings);
    let translation = node("Translation", false, &[0x09, 0x04, 0xb0, 0x04], &[]);
    node(
        "VS_VERSION_INFO",
        false,
        &fixed,
        &[node("StringFileInfo", true, &[], &[table]), node("VarFileInfo", true, &[], &[translation])],
    )
}

fn manifest() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="{name}" version="{version}.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
  </windowsSettings></application>
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
      processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>
"#,
        name = brand::NAME.replace(' ', "."),
        version = brand::VERSION
    )
}
