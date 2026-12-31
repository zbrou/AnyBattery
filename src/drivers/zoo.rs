//! Every driver against devices that answer anything. A driver that breaks closes the program.
//!
//!     cargo test -- --include-ignored --test-threads=1
//!
//! It uses the devices of the other tests, so they have to run one by one and this has to be the
//! last one, which is why its name is at the end of the alphabet.

use super::DRIVERS;
use crate::hid::fake;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

const ROUNDS: u64 = 300;

#[test]
#[ignore = "needs the devices of the other tests"]
fn no_answer_breaks_a_driver() {
    let mut seen = std::mem::take(&mut *fake::SEEN.lock().unwrap());
    let mut known = HashSet::new();
    seen.retain(|(d, answers)| known.insert(format!("{:?}", (d.vendor, d.product, d.bus, &d.label, &d.collections, answers))));
    let broken = Arc::new(Mutex::new(BTreeMap::<String, usize>::new()));
    let note = broken.clone();
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map_or(String::new(), |l| format!("{}:{}", l.file(), l.line()));
        *note.lock().unwrap().entry(format!("{place} {}", info.payload_as_str().unwrap_or_default())).or_default() += 1;
    }));
    let mut asked = BTreeSet::new();
    let mut tried = BTreeMap::<&str, usize>::new();
    for (index, (device, answers)) in seen.iter().enumerate() {
        let Some(driver) = DRIVERS.iter().find(|d| (d.supports)(device)) else { continue };
        *tried.entry(driver.name).or_default() += 1;
        for round in 0..ROUNDS {
            let (device, noise) = fake::noisy(device, answers, index as u64 * ROUNDS + round);
            let readings = catch_unwind(AssertUnwindSafe(|| (driver.read)(&device))).unwrap_or_default();
            for r in readings {
                let odd = r.level.is_some_and(|l| l > 100) || r.id.is_empty() || r.name.trim().is_empty() || r.name.len() > 80;
                if odd {
                    let what = format!("{} odd reading of {:04x}:{:04x}: {r:?}", driver.name, device.vendor, device.product);
                    *broken.lock().unwrap().entry(what).or_default() += 1;
                }
            }
            for (how, caps, data) in &noise.lock().unwrap_or_else(|e| e.into_inner()).sent {
                let end = data.iter().rposition(|b| *b != 0).map_or(1, |n| n + 1);
                let text = data[..end.min(12)].iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
                asked.insert(format!("{}\t{how}\t{:04x}:{:04x}\t{text}", driver.name, caps.page, caps.usage));
            }
        }
    }
    std::panic::set_hook(usual);
    if let Some(file) = std::env::var_os("ASKED") {
        let scripted = fake::SCRIPTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut lines = asked.into_iter().collect::<Vec<_>>();
        lines.push("# Scripted tests in order: VID:PID, operation, page:usage, full report".into());
        lines.extend(scripted.iter().cloned());
        assert!(std::fs::write(file, lines.join("\n")).is_ok(), "could not write ASKED");
    }
    let missing: Vec<_> = DRIVERS.iter().map(|d| d.name).filter(|name| !tried.contains_key(name)).collect();
    assert!(missing.is_empty(), "no other test opened a device of {missing:?}: run all of them, and one by one");
    let broken = broken.lock().unwrap();
    assert!(broken.is_empty(), "{broken:#?}");
}
