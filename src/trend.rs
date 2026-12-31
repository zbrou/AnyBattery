//! Guesses how long a battery will last from how fast it has been going down.

/// Learns from the readings of one device. Only counts time in which the device was in use.
///
/// It adds up the points that went and the time they took, and a level that goes up again gives its
/// points back. A level worked out from the voltage (`rough`) moves up and down on its own: counting
/// only the falls made a headset with 14 hours left look as if it had 3.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Trend {
    /// The last level, or zero if there is none yet.
    last: u8,
    /// Seconds of use since the level changed. None while nobody knows when it did, because the
    /// device had just been charged, or it was off.
    since: Option<u32>,
    /// Percentage points that went...
    points: f32,
    /// ...and the seconds of use that they took.
    time: f32,
    /// Seconds of use that will not count, after a charge.
    settling: u32,
}

/// What it remembers, in points. More would take too long to notice that the use has changed.
const MEMORY: f32 = 25.0;
/// More than this in one go is not use: another battery, a charge that nobody mentioned.
const JUMP: i16 = 15;
/// The voltage falls fast for a while after a charge, and that says nothing about the use.
const SETTLE: u32 = 1_800;

impl Trend {
    /// Take a new reading. `elapsed` is the time since the previous one if the device
    /// was there all along, or zero if it was off in between.
    pub fn update(&mut self, level: u8, charging: bool, elapsed: u32, rough: bool) {
        let lost = self.last as i16 - level as i16;
        if charging || self.last == 0 {
            (self.last, self.since) = (level, None);
            self.settling = if charging && rough { SETTLE } else { 0 };
            return;
        }
        self.last = level;
        if self.settling > 0 {
            self.settling = self.settling.saturating_sub(elapsed);
            return;
        }
        if elapsed == 0 {
            // Points lost while it was off, or while nobody asked, took an unknown time.
            self.since = self.since.filter(|_| lost == 0);
            return;
        }
        self.since = self.since.map(|seconds| seconds.saturating_add(elapsed));
        if lost == 0 {
            return;
        }
        let odd = lost < -JUMP || rough && lost > JUMP;
        if let Some(seconds) = self.since.filter(|_| !odd) {
            self.time += seconds as f32;
            self.points = (self.points + lost as f32).max(0.0);
            if self.points > MEMORY {
                self.time *= MEMORY / self.points;
                self.points = MEMORY;
            }
        }
        self.since = (!odd).then_some(0);
    }

    /// Seconds of use left at this level, once there is enough to go by.
    pub fn left(&self, level: u8, rough: bool) -> Option<u32> {
        let (points, time) = if rough { (8.0, 3_600.0) } else { (3.0, 0.0) };
        (self.points >= points && self.time >= time).then_some((self.time / self.points * level as f32) as u32)
    }

    pub fn to_text(&self) -> String {
        let since = self.since.map_or("-".to_string(), |s| s.to_string());
        format!("{} {since} {:.1} {:.0}", self.last, self.points, self.time)
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let mut parts = text.split(' ');
        Some(Trend {
            last: parts.next()?.parse().ok()?,
            since: match parts.next()? {
                "-" => None,
                seconds => Some(seconds.parse().ok()?),
            },
            points: amount(parts.next()?)?.min(MEMORY),
            time: amount(parts.next()?)?,
            settling: 0,
        })
    }

    /// What version 1.0.0 saved: the last level, seconds, the seconds of each point and the points.
    /// It is only right for the devices that know their level.
    pub fn from_first_version(text: &str) -> Option<Self> {
        let mut parts = text.split(' ');
        let last = parts.next()?.parse().ok()?;
        let pace = amount(parts.nth(1)?)?;
        let points = amount(parts.next()?)?.min(MEMORY);
        Some(Trend { last, points, time: pace * points, ..Trend::default() })
    }
}

fn amount(text: &str) -> Option<f32> {
    text.parse().ok().filter(|n: &f32| n.is_finite() && *n >= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIVE_MINUTES: u32 = 300;

    fn hours(trend: &Trend, level: u8, rough: bool) -> f32 {
        trend.left(level, rough).expect("no guess yet") as f32 / 3_600.0
    }

    #[test]
    fn steady_use_gives_a_steady_answer() {
        let mut trend = Trend::default();
        let mut level = 80;
        trend.update(level, false, 0, false);
        for _ in 0..10 {
            for _ in 0..12 {
                trend.update(level, false, FIVE_MINUTES, false);
            }
            level -= 1;
        }
        // One point per hour: about 71 hours left at 71 %.
        let hours = hours(&trend, 71, false);
        assert!((68.0..74.0).contains(&hours), "{hours}");
    }

    #[test]
    fn says_nothing_too_early() {
        let mut trend = Trend::default();
        trend.update(50, false, 0, false);
        // Nobody knows for how long it had been at 50 %.
        trend.update(49, false, 600, false);
        trend.update(47, false, 600, false);
        assert_eq!(trend.left(47, false), None);
        trend.update(46, false, 600, false);
        assert_eq!(trend.left(46, false), Some(46 * 400));
        // The voltage needs more time than that.
        assert_eq!(trend.left(46, true), None);
    }

    /// Like a G733: five points per hour, and up to six more or less depending on the sound.
    #[test]
    fn a_level_that_goes_up_and_down_does_not_look_faster() {
        let mut trend = Trend::default();
        trend.update(90, false, 0, true);
        for step in 1..=48 {
            let swing = [0, 5, -4, 6, -6, 2][step % 6];
            let level = (90.0 - step as f32 * 5.0 / 12.0) as i16 + swing;
            trend.update(level as u8, false, FIVE_MINUTES, true);
        }
        let hours = hours(&trend, 70, true);
        assert!((10.0..20.0).contains(&hours), "{hours} and not about 14");
    }

    #[test]
    fn charging_and_time_off_do_not_count() {
        let mut trend = Trend::default();
        trend.update(50, false, 0, false);
        trend.update(49, false, FIVE_MINUTES, false);
        trend.update(40, false, 36_000, false);
        let before = trend.left(40, false);
        assert_eq!(before, Some(40 * 4_000));
        trend.update(30, false, 0, false);
        trend.update(90, true, 3_600, false);
        trend.update(90, false, 0, false);
        trend.update(89, false, FIVE_MINUTES, false);
        assert_eq!(trend.left(40, false), before);
        // Another battery, or a charge that the device does not mention.
        trend.update(20, false, FIVE_MINUTES, false);
        let before = trend.left(40, false);
        trend.update(100, false, FIVE_MINUTES, false);
        trend.update(99, false, FIVE_MINUTES, false);
        assert_eq!(trend.left(40, false), before);
    }

    #[test]
    fn the_voltage_settles_after_a_charge() {
        let (mut trend, mut other) = (Trend::default(), Trend::default());
        for (trend, rough) in [(&mut trend, true), (&mut other, false)] {
            trend.update(100, true, 0, rough);
            for level in [96, 93, 91, 89, 88, 87] {
                trend.update(level, false, FIVE_MINUTES, rough);
            }
        }
        assert_eq!((trend.points, trend.time), (0.0, 0.0));
        assert_eq!(other.points, 9.0);
    }

    #[test]
    fn survives_being_saved() {
        let mut trend = Trend::default();
        trend.update(50, false, 0, false);
        assert_eq!(Trend::from_text(&trend.to_text()), Some(trend));
        trend.update(49, false, 600, false);
        trend.update(45, false, 9_000, false);
        assert_eq!(Trend::from_text(&trend.to_text()), Some(trend));
        for wrong in ["", "garbage", "1 2 NaN 3", "1 2 3", "1 x 3 4", "1 2 -3 4", "300 2 3 4"] {
            assert_eq!(Trend::from_text(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn keeps_what_the_first_version_had_learned() {
        let trend = Trend::from_first_version("19 1119 980 4").unwrap();
        assert_eq!(trend.left(19, false), Some(19 * 980));
        assert_eq!(Trend::from_first_version("71 302 inf 26"), None);
        assert_eq!(Trend::from_first_version("71 302"), None);
    }
}
