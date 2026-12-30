//! Bitrate for sharing this screen, from how long each second the link had no room for the
//! next frame. Waiting means the link carries less than the encoder makes: lower the bitrate
//! before frames back up. A link that keeps up for a while gets the bitrate back step by step.

/// Waiting this long in one second (6 frames at 30 fps) means the link cannot keep up.
const BUSY_MS: u32 = 200;
/// Waiting less than this in one second means the link has room to spare.
const IDLE_MS: u32 = 20;

#[derive(Debug, Clone)]
pub struct ShareRate {
    base: u32,
    current: u32,
    busy: u32,
    idle: u32,
}

impl ShareRate {
    pub fn new(base: u32) -> Self {
        Self {
            base,
            current: base,
            busy: 0,
            idle: 0,
        }
    }

    pub fn current(&self) -> u32 {
        self.current
    }

    /// One second's sample: frames sent and milliseconds spent waiting for room. Returns the
    /// bitrate to use next: 3/4 after two busy seconds in a row (never below 1/4 of the base),
    /// plus 1/10 of the base after eight idle seconds in a row (never above the base).
    pub fn next(&mut self, sent: u32, waited_ms: u32) -> u32 {
        if sent == 0 && waited_ms < BUSY_MS {
            // Nothing to judge: the share was starting or paused.
            self.busy = 0;
            self.idle = 0;
            return self.current;
        }
        self.busy = if waited_ms >= BUSY_MS {
            self.busy + 1
        } else {
            0
        };
        self.idle = if waited_ms < IDLE_MS {
            self.idle + 1
        } else {
            0
        };
        if self.busy >= 2 {
            self.busy = 0;
            self.current = (self.current / 4 * 3).max(self.base / 4);
        } else if self.idle >= 8 {
            self.idle = 0;
            self.current = (self.current + self.base / 10).min(self.base);
        }
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_that_cannot_keep_up_lowers_the_bitrate_to_a_floor() {
        let mut rate = ShareRate::new(10_000_000);
        assert_eq!(
            rate.next(20, 300),
            10_000_000,
            "one busy second is not enough"
        );
        assert_eq!(rate.next(20, 300), 7_500_000);
        for _ in 0..20 {
            rate.next(10, 500);
        }
        assert_eq!(rate.current(), 2_500_000);
    }

    #[test]
    fn a_link_with_room_gets_the_bitrate_back_up_to_the_base() {
        let mut rate = ShareRate::new(10_000_000);
        rate.next(20, 300);
        rate.next(20, 300);
        assert_eq!(rate.current(), 7_500_000);
        for _ in 0..7 {
            assert_eq!(rate.next(30, 0), 7_500_000);
        }
        assert_eq!(rate.next(30, 0), 8_500_000);
        for _ in 0..40 {
            rate.next(30, 5);
        }
        assert_eq!(rate.current(), 10_000_000);
    }

    #[test]
    fn a_middling_second_breaks_both_streaks() {
        let mut rate = ShareRate::new(10_000_000);
        rate.next(20, 300);
        rate.next(20, 100);
        assert_eq!(rate.next(20, 300), 10_000_000);
        rate.next(0, 0);
        assert_eq!(
            rate.next(20, 300),
            10_000_000,
            "a paused second resets the streak"
        );
    }
}
