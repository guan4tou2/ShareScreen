//! How often the sharing worker may come back on its own after it stops unexpectedly.
use std::time::{Duration, Instant};

/// A few automatic restarts, then a person decides. A worker that keeps failing (a locked
/// desktop, a broken identity) must not loop.
#[derive(Debug, Default)]
pub struct RestartBudget {
    recent: Vec<Instant>,
}

impl RestartBudget {
    pub const LIMIT: usize = 3;
    pub const WINDOW: Duration = Duration::from_secs(600);
    /// Wait before restarting, so the input guardian finishes releasing keys.
    pub const DELAY: Duration = Duration::from_secs(2);

    /// Spends one restart: the attempt number (1-based), or None when the budget is used up.
    pub fn take(&mut self, now: Instant) -> Option<usize> {
        self.recent
            .retain(|t| now.duration_since(*t) < Self::WINDOW);
        if self.recent.len() >= Self::LIMIT {
            return None;
        }
        self.recent.push(now);
        Some(self.recent.len())
    }

    /// A start by a person gives the full budget back.
    pub fn reset(&mut self) {
        self.recent.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_restarts_then_a_person_decides() {
        let mut budget = RestartBudget::default();
        let start = Instant::now();
        assert_eq!(budget.take(start), Some(1));
        assert_eq!(budget.take(start + Duration::from_secs(5)), Some(2));
        assert_eq!(budget.take(start + Duration::from_secs(10)), Some(3));
        assert_eq!(budget.take(start + Duration::from_secs(15)), None);
    }

    #[test]
    fn old_restarts_expire_and_a_manual_start_resets() {
        let mut budget = RestartBudget::default();
        let start = Instant::now();
        for _ in 0..3 {
            budget.take(start);
        }
        assert_eq!(budget.take(start + RestartBudget::WINDOW), Some(1));
        budget.reset();
        assert_eq!(budget.take(start + RestartBudget::WINDOW), Some(1));
    }
}
