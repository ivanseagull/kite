//! How often an account may act, and what to do when an action fails.
//!
//! Telegram bans accounts for behaving like software, so pacing is not a knob
//! bolted on at the end, it is the part that decides whether the account
//! survives. Everything here is a pure function over numbers: the scheduler
//! supplies the clock and the dice, which is also what makes it testable.

use std::time::Duration;

/// An hour, the window the quota is counted over.
const WINDOW: i64 = 3600;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// Shortest gap between two actions on the same account.
    pub gap: Duration,
    /// How far the gap may be stretched, as a share of itself. A perfectly
    /// even rhythm is a signal in its own right.
    pub jitter: f64,
    /// Most actions within an hour.
    pub per_hour: usize,
    /// Wait after the first failure. Every further attempt doubles it.
    pub backoff: Duration,
    /// The backoff stops growing here.
    pub backoff_ceiling: Duration,
    /// Attempts before a task is given up on.
    pub attempts: i64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            gap: Duration::from_secs(20),
            jitter: 0.5,
            per_hour: 60,
            backoff: Duration::from_secs(30),
            backoff_ceiling: Duration::from_secs(WINDOW as u64),
            attempts: 5,
        }
    }
}

/// What to do with a task that just failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Put it back, not before this moment.
    Retry(i64),
    /// Out of attempts, or the failure is not the kind that passes.
    GiveUp,
}

impl Limits {
    /// The earliest moment this account may act, given when it acted before.
    /// `recent` is newest first, which is the order the queue stores it in.
    ///
    /// `roll` is a number in zero to one, so the caller owns the randomness
    /// and a test can pin it.
    pub fn next_slot(&self, recent: &[i64], now: i64, roll: f64) -> i64 {
        let after_gap = match recent.first() {
            None => now,
            Some(last) => last + self.spread(roll),
        };

        // The quota is a sliding window: the oldest action inside it has to
        // fall out before another one fits.
        let after_quota = match recent.get(self.per_hour.saturating_sub(1)) {
            None => now,
            Some(oldest) => oldest + WINDOW,
        };

        now.max(after_gap).max(after_quota)
    }

    /// The gap stretched by its share of jitter.
    fn spread(&self, roll: f64) -> i64 {
        let gap = self.gap.as_secs_f64();
        (gap + gap * self.jitter * roll.clamp(0.0, 1.0)).round() as i64
    }

    /// How long to wait before attempt number `attempts` plus one. Doubles
    /// each time and stops at the ceiling.
    pub fn backoff_for(&self, attempts: i64) -> Duration {
        let steps = attempts.clamp(1, 32) - 1;
        let grown = self.backoff.saturating_mul(1u32 << steps.min(31));

        grown.min(self.backoff_ceiling)
    }

    /// What a failed attempt earns. A flood wait wins over the backoff,
    /// because Telegram said exactly how long it wants to be left alone, and
    /// guessing shorter is how an account gets limited harder.
    pub fn after_failure(&self, attempts: i64, now: i64, flood_wait: Option<u32>) -> Verdict {
        if let Some(seconds) = flood_wait {
            return Verdict::Retry(now + i64::from(seconds));
        }

        if attempts >= self.attempts {
            return Verdict::GiveUp;
        }

        Verdict::Retry(now + self.backoff_for(attempts).as_secs() as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_700_000_000;

    fn limits() -> Limits {
        Limits {
            gap: Duration::from_secs(10),
            jitter: 0.0,
            per_hour: 3,
            backoff: Duration::from_secs(30),
            backoff_ceiling: Duration::from_secs(300),
            attempts: 4,
        }
    }

    #[test]
    fn an_account_that_never_acted_may_act_now() {
        assert_eq!(limits().next_slot(&[], NOW, 0.0), NOW);
    }

    #[test]
    fn the_gap_is_counted_from_the_last_action() {
        assert_eq!(limits().next_slot(&[NOW - 4], NOW, 0.0), NOW + 6);
    }

    #[test]
    fn a_gap_that_has_already_passed_does_not_hold_anything_back() {
        assert_eq!(limits().next_slot(&[NOW - 600], NOW, 0.0), NOW);
    }

    #[test]
    fn jitter_only_ever_stretches_the_gap() {
        let limits = Limits {
            jitter: 0.5,
            ..limits()
        };

        assert_eq!(limits.next_slot(&[NOW], NOW, 0.0), NOW + 10);
        assert_eq!(limits.next_slot(&[NOW], NOW, 1.0), NOW + 15);
        assert_eq!(limits.next_slot(&[NOW], NOW, 0.5), NOW + 13);
    }

    #[test]
    fn a_roll_outside_the_range_is_pulled_back_in() {
        let limits = Limits {
            jitter: 0.5,
            ..limits()
        };

        assert_eq!(limits.next_slot(&[NOW], NOW, -5.0), NOW + 10);
        assert_eq!(limits.next_slot(&[NOW], NOW, 9.0), NOW + 15);
    }

    #[test]
    fn the_quota_waits_for_the_oldest_action_to_fall_out_of_the_window() {
        let recent = [NOW - 100, NOW - 200, NOW - 300];

        assert_eq!(limits().next_slot(&recent, NOW, 0.0), NOW - 300 + WINDOW);
    }

    #[test]
    fn a_quota_that_is_not_full_yet_only_obeys_the_gap() {
        let recent = [NOW - 100, NOW - 200];

        assert_eq!(limits().next_slot(&recent, NOW, 0.0), NOW);
    }

    #[test]
    fn the_backoff_doubles_and_then_stops_growing() {
        let limits = limits();

        assert_eq!(limits.backoff_for(1), Duration::from_secs(30));
        assert_eq!(limits.backoff_for(2), Duration::from_secs(60));
        assert_eq!(limits.backoff_for(3), Duration::from_secs(120));
        assert_eq!(limits.backoff_for(4), Duration::from_secs(240));
        assert_eq!(limits.backoff_for(5), Duration::from_secs(300));
        assert_eq!(limits.backoff_for(40), Duration::from_secs(300));
    }

    #[test]
    fn a_failure_buys_another_attempt_until_they_run_out() {
        let limits = limits();

        assert_eq!(limits.after_failure(1, NOW, None), Verdict::Retry(NOW + 30));
        assert_eq!(
            limits.after_failure(3, NOW, None),
            Verdict::Retry(NOW + 120)
        );
        assert_eq!(limits.after_failure(4, NOW, None), Verdict::GiveUp);
    }

    #[test]
    fn a_flood_wait_is_obeyed_however_many_attempts_are_left() {
        let limits = limits();

        assert_eq!(
            limits.after_failure(1, NOW, Some(900)),
            Verdict::Retry(NOW + 900)
        );
        assert_eq!(
            limits.after_failure(99, NOW, Some(900)),
            Verdict::Retry(NOW + 900)
        );
    }

    #[test]
    fn the_defaults_are_slower_than_a_person_typing() {
        let limits = Limits::default();

        assert!(limits.gap >= Duration::from_secs(10));
        assert!(limits.per_hour <= 100);
        assert!(limits.jitter > 0.0);
    }
}
