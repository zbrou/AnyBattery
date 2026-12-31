//! Guesses how long a battery will last from how fast it has been going down.

/// Learns from the readings of one device. Only counts time in which the device was in use.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Trend {
    /// Level at the last change.
    mark: u8,
    /// Seconds of use since then.
    active: u32,
    /// Seconds of use per percentage point.
    pace: f32,
    /// Percentage points seen so far.
    seen: u16,
}

/// Drop needed before saying anything. Less than this is noise.
const ENOUGH: u16 = 4;

impl Trend {
    /// Take a new reading. `elapsed` is the time since the previous one if the device
    /// was there all along, or zero if it was off in between.
    pub fn update(&mut self, level: u8, charging: bool, elapsed: u32) {
        if charging || level > self.mark || self.mark == 0 {
            self.mark = level;
            self.active = 0;
            return;
        }
        self.active = self.active.saturating_add(elapsed);
        let drop = self.mark - level;
        if drop == 0 {
            return;
        }
        // Points lost while it was off, or while nobody asked, took an unknown time.
        if self.active > 0 && elapsed > 0 {
            let pace = self.active as f32 / drop as f32;
            // Recent use weighs more, but one odd reading cannot turn everything upside down.
            let weight = if self.seen == 0 { 1.0 } else { (drop as f32 * 0.15).min(0.5) };
            self.pace += (pace - self.pace) * weight;
            self.seen = self.seen.saturating_add(drop as u16);
        }
        self.mark = level;
        self.active = 0;
    }

    /// Seconds of use left at this level, once there is enough to go by.
    pub fn left(&self, level: u8) -> Option<u32> {
        (self.seen >= ENOUGH && self.pace > 0.0).then_some((self.pace * level as f32) as u32)
    }

    pub fn to_text(&self) -> String {
        format!("{} {} {:.0} {}", self.mark, self.active, self.pace, self.seen)
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let mut parts = text.split(' ');
        let trend = Trend {
            mark: parts.next()?.parse().ok()?,
            active: parts.next()?.parse().ok()?,
            pace: parts.next()?.parse().ok().filter(|p: &f32| p.is_finite() && *p >= 0.0)?,
            seen: parts.next()?.parse().ok()?,
        };
        Some(trend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_use_gives_a_steady_answer() {
        let mut trend = Trend::default();
        let mut level = 80;
        trend.update(level, false, 0);
        for _ in 0..10 {
            for _ in 0..12 {
                trend.update(level, false, 300);
            }
            level -= 1;
        }
        // One point per hour: about 71 hours left at 71 %.
        let hours = trend.left(71).unwrap() as f32 / 3600.0;
        assert!((65.0..78.0).contains(&hours), "{hours}");
    }

    #[test]
    fn says_nothing_too_early() {
        let mut trend = Trend::default();
        trend.update(50, false, 0);
        trend.update(49, false, 600);
        assert_eq!(trend.left(49), None);
    }

    #[test]
    fn charging_and_time_off_do_not_count() {
        let mut trend = Trend::default();
        trend.update(50, false, 0);
        trend.update(40, false, 36_000);
        let before = trend.left(40);
        trend.update(90, true, 3_600);
        trend.update(90, false, 0);
        trend.update(90, false, 0);
        assert_eq!(trend.left(40), before);
    }

    #[test]
    fn survives_being_saved() {
        let mut trend = Trend::default();
        trend.update(50, false, 0);
        trend.update(45, false, 9_000);
        assert_eq!(Trend::from_text(&trend.to_text()), Some(trend));
        assert_eq!(Trend::from_text("1 2 NaN 3"), None);
        assert_eq!(Trend::from_text("garbage"), None);
    }
}
