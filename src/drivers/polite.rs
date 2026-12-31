//! When to ask a keyboard, and what to say in the meantime.
//!
//! To most wireless keyboards the question travels by radio, and people notice it:
//!
//! - It wakes the keyboard up, or starts its sleep timer again. One woke up every few minutes
//!   during a film, and the player took it for a key (HeyOkay/HaloBattery#458).
//! - While they answer, some lose the release of a key that goes up, and Windows then repeats
//!   that key until another one is pressed (bakiakyol/aula-f75-hub, docs/protocol.md).
//! - Some do not know the question and drop their connection (HeyOkay/HaloBattery#937).
//!
//! So these keyboards are asked seldom, and only while somebody is at the computer with the hands
//! still. In between they keep the level they gave last. One that never answers is asked less and
//! less, and not at all once it is clear that it does not understand.

use crate::hid::{self, HidDevice};
use crate::model::{Power, Reading};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Name of a keyboard that does not say which one it is.
pub const ANY: &str = "Wireless Keyboard";
/// How often a keyboard is asked, at most. Many go to sleep after one to five minutes, and a
/// question every minute would never let them.
pub const USUAL: Duration = Duration::from_secs(4 * 60);
/// The same for one that was off the last time.
const AGAIN: Duration = Duration::from_secs(60);
/// The same for one that has not answered in the first [`ROUNDS`] and may not know the question.
const SELDOM: Duration = Duration::from_secs(30 * 60);
const ROUNDS: u8 = 12;
/// For how long the last level is repeated when it is not a good moment to ask.
const GOOD_FOR: Duration = Duration::from_secs(30 * 60);
/// How many questions a keyboard can leave without an answer before it is left alone. Only for
/// those that never answered: one that did may just be slow.
const PATIENCE: u8 = 3;

/// What came out of asking.
pub enum Answer {
    Is(Reading),
    /// The receiver says that it is off.
    Off,
    /// Nobody answers: it is off, asleep or does not know the question.
    Silence,
    /// It is on and did not answer.
    Mute,
    /// It must not be asked again.
    LeaveAlone,
}

/// What is known of one keyboard since the program started.
struct Memory {
    /// Vendor, product and place.
    device: (u16, u16, u32),
    asked: Option<Instant>,
    /// Last reading that had a level.
    last: Option<Reading>,
    /// When it gave that level. Nothing if it did not answer the last time.
    since: Option<Instant>,
    /// Times without an answer, for one that has never given any.
    silent: u8,
    mute: u8,
}

static MEMORIES: Mutex<Vec<Memory>> = Mutex::new(Vec::new());

/// Read a keyboard with `ask`, at most once in `every`.
///
/// `ask` gets what it said the last time, without a level if it was off then, or nothing if it has
/// not said anything yet. `blank` is what to show in that case.
pub fn read(device: &HidDevice, every: Duration, blank: Reading, ask: impl FnOnce(Option<&Reading>) -> Answer) -> Vec<Reading> {
    let mut memory = recall((device.vendor, device.product, device.place));
    let reading = memory.round(every, blank, hid::hands_still, ask);
    keep(memory);
    vec![reading]
}

fn memories() -> MutexGuard<'static, Vec<Memory>> {
    MEMORIES.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn recall(device: (u16, u16, u32)) -> Memory {
    let mut all = memories();
    match all.iter().position(|m| m.device == device) {
        Some(at) => all.swap_remove(at),
        None => Memory { device, asked: None, last: None, since: None, silent: 0, mute: 0 },
    }
}

fn keep(memory: Memory) {
    // The scripted devices of different tests are all in place 0.
    if !cfg!(test) || memory.device.2 != 0 {
        memories().push(memory);
    }
}

impl Memory {
    fn round(
        &mut self,
        every: Duration,
        blank: Reading,
        good_moment: impl FnOnce() -> bool,
        ask: impl FnOnce(Option<&Reading>) -> Answer,
    ) -> Reading {
        let wait = match (&self.last, self.since) {
            (_, Some(_)) => every,
            (None, None) if self.silent >= ROUNDS => every.max(SELDOM),
            _ => every.min(AGAIN),
        };
        let due = self.asked.is_none_or(|asked| asked.elapsed() >= wait);
        if due && self.mute < PATIENCE && good_moment() {
            self.asked = Some(Instant::now());
            match ask(self.now().as_ref()) {
                Answer::Is(reading) => {
                    self.last = Some(reading);
                    self.since = Some(Instant::now());
                }
                Answer::Off => self.since = None,
                Answer::Silence => (self.since, self.silent) = (None, self.silent.saturating_add(1)),
                Answer::Mute if self.last.is_some() => {}
                Answer::Mute => self.mute += 1,
                Answer::LeaveAlone => (self.since, self.mute) = (None, PATIENCE),
            }
        }
        self.now().unwrap_or(blank)
    }

    /// The last reading, without its level if that is too old or it was off afterwards.
    fn now(&self) -> Option<Reading> {
        let last = self.last.clone()?;
        let good = self.since.is_some_and(|since| since.elapsed() < GOOD_FOR);
        Some(if good { last } else { Reading { level: None, power: Power::OnBattery, ..last } })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;

    const NOW: Duration = Duration::ZERO;
    const LATER: Duration = Duration::from_secs(3600);

    fn blank() -> Reading {
        Reading::new("1:1".into(), "Keyboard", Kind::Keyboard).unsure()
    }

    fn named(level: u8) -> Answer {
        Answer::Is(Reading::new("1:1".into(), "Good keyboard", Kind::Keyboard).level(level))
    }

    fn new() -> Memory {
        recall((1, 1, 0))
    }

    #[test]
    fn between_questions_it_keeps_its_level() {
        let mut memory = new();
        assert_eq!(memory.round(LATER, blank(), || true, |_| named(40)).level, Some(40));
        assert_eq!(memory.round(LATER, blank(), || true, |_| panic!("too soon")).level, Some(40));
        assert_eq!(memory.round(NOW, blank(), || false, |_| panic!("somebody is typing")).level, Some(40));
        assert_eq!(memory.round(NOW, blank(), || true, |last| named(last.unwrap().level.unwrap() - 1)).level, Some(39));
    }

    #[test]
    fn one_that_is_off_keeps_everything_but_its_level() {
        let mut memory = new();
        memory.round(NOW, blank(), || true, |_| named(40));
        let off = memory.round(NOW, blank(), || true, |_| Answer::Off);
        assert_eq!((off.level, &*off.name), (None, "Good keyboard"));
        // The next time it is known that it was off.
        let ask = |last: Option<&Reading>| if last.unwrap().level.is_none() { named(80) } else { Answer::Off };
        assert_eq!(memory.round(NOW, blank(), || true, ask).level, Some(80));
    }

    #[test]
    fn one_that_does_not_understand_is_left_alone() {
        let mut memory = new();
        for _ in 0..PATIENCE {
            memory.asked = None;
            assert_eq!(memory.round(NOW, blank(), || true, |_| Answer::Mute), blank());
        }
        memory.asked = None;
        assert_eq!(memory.round(NOW, blank(), || true, |_| panic!("asked again")), blank());
        let mut memory = new();
        memory.round(NOW, blank(), || true, |_| Answer::LeaveAlone);
        memory.asked = None;
        memory.round(NOW, blank(), || true, |_| panic!("asked again"));
    }

    #[test]
    fn one_that_never_answers_is_asked_less() {
        let mut memory = new();
        let mut asked = 0;
        for _ in 0..2 * ROUNDS {
            // A minute later.
            memory.asked = memory.asked.and_then(|at| at.checked_sub(AGAIN));
            memory.round(
                USUAL,
                blank(),
                || true,
                |_| {
                    asked += 1;
                    Answer::Silence
                },
            );
        }
        assert_eq!(asked, ROUNDS);
        memory.asked = None;
        assert_eq!(memory.round(USUAL, blank(), || true, |_| named(40)).level, Some(40));
        // Once it has answered it is tried every minute, also after it was off.
        memory.round(NOW, blank(), || true, |_| Answer::Silence);
        memory.asked = memory.asked.and_then(|at| at.checked_sub(AGAIN));
        assert_eq!(memory.round(USUAL, blank(), || true, |_| named(41)).level, Some(41));
    }

    #[test]
    fn one_that_is_slow_is_not_given_up() {
        let mut memory = new();
        memory.round(NOW, blank(), || true, |_| named(40));
        for _ in 0..10 {
            assert_eq!(memory.round(NOW, blank(), || true, |_| Answer::Mute).level, Some(40));
        }
        assert_eq!(memory.round(NOW, blank(), || true, |_| named(39)).level, Some(39));
    }

    #[test]
    fn keyboards_are_told_apart() {
        keep(Memory { mute: 1, ..recall((1, 2, 3)) });
        assert_eq!(recall((1, 2, 4)).mute, 0);
        assert_eq!(recall((1, 2, 3)).mute, 1);
    }
}
