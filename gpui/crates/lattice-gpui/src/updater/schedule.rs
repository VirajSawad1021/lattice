//! Pure scheduling policy for automatic update checks and offer cooldowns.
//!
//! Automatic checks follow real wall-clock time (`SystemTime`) so sleep counts
//! toward the hourly interval, retry a failed check after 15 minutes, and quiet
//! a dismissed "New version" offer for 24 hours unless a newer version arrives.

use std::time::{Duration, SystemTime};

/// How long after a successful check before another automatic check runs,
/// measured on the wall clock so sleep counts.
pub(super) const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// How long after a failed automatic check before trying again.
pub(super) const RETRY_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// How often the awake poll checks the wall clock.
pub(super) const POLL_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Pause after system wake so Wi-Fi and DNS can come back before fetching.
pub(super) const WAKE_SETTLE: Duration = Duration::from_secs(5);
/// How long a dismissed "New version" offer stays quiet for the same version.
pub(super) const DISMISSED_REMIND_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LastCheckOutcome {
    Succeeded,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LastCheck {
    pub(super) at: SystemTime,
    pub(super) outcome: LastCheckOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DismissedOffer {
    pub(super) version: String,
    pub(super) at: SystemTime,
}

/// Whether an automatic update check should run at `now`, based on real
/// wall-clock time since `last` so sleep counts toward the interval.
pub(super) fn should_check(now: SystemTime, last: Option<LastCheck>) -> bool {
    let Some(last) = last else {
        return true;
    };
    let interval = match last.outcome {
        LastCheckOutcome::Succeeded => CHECK_INTERVAL,
        LastCheckOutcome::Failed => RETRY_INTERVAL,
    };
    match now.duration_since(last.at) {
        Ok(elapsed) => elapsed >= interval,
        // Clock moved backwards: re-anchor on the next check instead of
        // waiting out the skew.
        Err(_) => true,
    }
}

/// Whether a wake event at `woke_at` should trigger a check at `now`
/// (after [`WAKE_SETTLE`]): either a normal check is due, or an earlier
/// check failed during the wake settle window before the network came back.
pub(super) fn should_check_after_wake(
    now: SystemTime,
    woke_at: SystemTime,
    last: Option<LastCheck>,
) -> bool {
    if should_check(now, last) {
        return true;
    }
    matches!(
        last,
        Some(LastCheck {
            at,
            outcome: LastCheckOutcome::Failed,
        }) if at >= woke_at
    )
}

/// How long the awake poll should wait before checking the wall clock again.
/// Capped at [`POLL_INTERVAL`] (10 minutes), and shortened when a retry or
/// hourly check is due sooner.
pub(super) fn next_poll_delay(now: SystemTime, last: Option<LastCheck>) -> Duration {
    let Some(last) = last else {
        return POLL_INTERVAL;
    };
    let interval = match last.outcome {
        LastCheckOutcome::Succeeded => CHECK_INTERVAL,
        LastCheckOutcome::Failed => RETRY_INTERVAL,
    };
    let remaining = match now.duration_since(last.at) {
        Ok(elapsed) => interval.saturating_sub(elapsed),
        Err(_) => Duration::ZERO,
    };
    if remaining.is_zero() {
        POLL_INTERVAL
    } else {
        remaining.min(POLL_INTERVAL)
    }
}

/// Whether the "New version" offer for `version` should be shown at `now`.
/// Manual checks (`announce`) always show; a dismissed offer for the same
/// version stays quiet for [`DISMISSED_REMIND_INTERVAL`] unless a newer
/// version arrives.
pub(super) fn should_offer(
    version: &str,
    now: SystemTime,
    dismissed: Option<&DismissedOffer>,
    announce: bool,
) -> bool {
    if announce {
        return true;
    }
    let Some(dismissed) = dismissed else {
        return true;
    };
    if dismissed.version != version {
        return true;
    }
    match now.duration_since(dismissed.at) {
        Ok(elapsed) => elapsed >= DISMISSED_REMIND_INTERVAL,
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::{
        CHECK_INTERVAL, DISMISSED_REMIND_INTERVAL, DismissedOffer, LastCheck, LastCheckOutcome,
        POLL_INTERVAL, RETRY_INTERVAL, next_poll_delay, should_check, should_check_after_wake,
        should_offer,
    };

    #[test]
    fn should_check_uses_real_elapsed_time_across_sleep() {
        let start = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        assert!(should_check(start, None));

        let ok = Some(LastCheck {
            at: start,
            outcome: LastCheckOutcome::Succeeded,
        });
        assert!(!should_check(
            start + CHECK_INTERVAL - Duration::from_secs(1),
            ok,
        ));
        assert!(should_check(start + CHECK_INTERVAL, ok));
        // Four hours of wall-clock time (e.g. Mac slept) triggers immediately.
        assert!(should_check(start + Duration::from_secs(4 * 60 * 60), ok));
        // Clock moving backwards re-anchors instead of stalling.
        assert!(should_check(start - Duration::from_secs(60), ok));
    }

    #[test]
    fn should_check_retries_failed_check_after_fifteen_minutes() {
        let start = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let failed = Some(LastCheck {
            at: start,
            outcome: LastCheckOutcome::Failed,
        });
        assert!(!should_check(
            start + RETRY_INTERVAL - Duration::from_secs(1),
            failed,
        ));
        assert!(should_check(start + RETRY_INTERVAL, failed));

        // 10 minutes after a failure, the awake poll shortens to the 5 minutes left.
        assert_eq!(
            next_poll_delay(start + POLL_INTERVAL, failed),
            RETRY_INTERVAL - POLL_INTERVAL,
        );
        // Once due, next_poll_delay returns POLL_INTERVAL rather than spinning.
        assert_eq!(
            next_poll_delay(start + RETRY_INTERVAL, failed),
            POLL_INTERVAL
        );
    }

    #[test]
    fn should_check_after_wake_retries_failure_from_wake_settle_window() {
        let start = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let woke_at = start + Duration::from_secs(30 * 60);
        let after_settle = woke_at + Duration::from_secs(5);

        // A failure 5 minutes before wake still waits out its 15-minute backoff.
        let failed_earlier = Some(LastCheck {
            at: woke_at - Duration::from_secs(5 * 60),
            outcome: LastCheckOutcome::Failed,
        });
        assert!(!should_check_after_wake(
            after_settle,
            woke_at,
            failed_earlier,
        ));

        // A failure right after wake (e.g. app activated before Wi-Fi returned)
        // retries once the wake settle delay finishes.
        let failed_at_wake = Some(LastCheck {
            at: woke_at + Duration::from_secs(1),
            outcome: LastCheckOutcome::Failed,
        });
        assert!(should_check_after_wake(
            after_settle,
            woke_at,
            failed_at_wake,
        ));

        // A check that already succeeded after wake does not run again.
        let succeeded_at_wake = Some(LastCheck {
            at: woke_at + Duration::from_secs(1),
            outcome: LastCheckOutcome::Succeeded,
        });
        assert!(!should_check_after_wake(
            after_settle,
            woke_at,
            succeeded_at_wake,
        ));
    }

    #[test]
    fn should_offer_quiets_dismissed_version_until_next_day_or_newer_release() {
        let start = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        assert!(should_offer("0.30.0", start, None, false));

        let dismissed = DismissedOffer {
            version: "0.30.0".to_string(),
            at: start,
        };
        assert!(!should_offer(
            "0.30.0",
            start + CHECK_INTERVAL,
            Some(&dismissed),
            false,
        ));
        assert!(!should_offer(
            "0.30.0",
            start + DISMISSED_REMIND_INTERVAL - Duration::from_secs(1),
            Some(&dismissed),
            false,
        ));
        assert!(should_offer(
            "0.30.0",
            start + DISMISSED_REMIND_INTERVAL,
            Some(&dismissed),
            false,
        ));
        // A newer release shows immediately even if the previous one was dismissed.
        assert!(should_offer(
            "0.30.1",
            start + CHECK_INTERVAL,
            Some(&dismissed),
            false,
        ));
        // Manual Check for Updates… always shows the offer.
        assert!(should_offer(
            "0.30.0",
            start + Duration::from_secs(60),
            Some(&dismissed),
            true,
        ));
    }
}
