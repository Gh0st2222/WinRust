//! Pure connectivity-aware hourly schedule state machine for background update checks.
//! Rules:
//! - On boot/start: if offline, wait quietly until internet returns (do not spam retries). If online, check now.
//! - After a check (if no update applied / waiting for next cycle): wait 1 hour (`CHECK_INTERVAL_SECS`).
//! - If internet drops *during* the 1-hour wait: let the 1-hour timer finish normally.
//! - When the 1-hour timer ends: if online, check now; if offline, stop the timer and wait until internet returns,
//!   then check immediately and restart the 1-hour wait.

pub const CHECK_INTERVAL_SECS: u64 = 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Ready to run an update check immediately.
    CheckNow,
    /// Counting down the 1-hour interval; stays counting even if the network drops mid-interval.
    WaitTimer { remaining_secs: u64 },
    /// No internet at boot or when the 1-hour timer ended; waits for connectivity before checking again.
    WaitForNetwork,
}

pub fn initial_phase(online: bool) -> Phase {
    if online { Phase::CheckNow } else { Phase::WaitForNetwork }
}

pub fn after_check() -> Phase {
    Phase::WaitTimer { remaining_secs: CHECK_INTERVAL_SECS }
}

pub fn step(phase: Phase, elapsed_secs: u64, online: bool) -> Phase {
    match phase {
        Phase::CheckNow => Phase::CheckNow,
        Phase::WaitTimer { remaining_secs } => {
            if elapsed_secs < remaining_secs {
                Phase::WaitTimer { remaining_secs: remaining_secs - elapsed_secs }
            } else if online {
                Phase::CheckNow
            } else {
                Phase::WaitForNetwork
            }
        }
        Phase::WaitForNetwork => {
            if online { Phase::CheckNow } else { Phase::WaitForNetwork }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_offline_waits_for_internet_then_checks_immediately() {
        let mut p = initial_phase(false);
        assert_eq!(p, Phase::WaitForNetwork);
        p = step(p, 60, false);
        assert_eq!(p, Phase::WaitForNetwork);
        p = step(p, 15, true);
        assert_eq!(p, Phase::CheckNow);
        p = after_check();
        assert_eq!(p, Phase::WaitTimer { remaining_secs: CHECK_INTERVAL_SECS });
    }

    #[test]
    fn boot_online_checks_then_waits_one_hour() {
        assert_eq!(initial_phase(true), Phase::CheckNow);
        assert_eq!(after_check(), Phase::WaitTimer { remaining_secs: 3600 });
    }

    #[test]
    fn offline_mid_hour_keeps_timer_running_until_it_ends() {
        let mut p = after_check();
        // Drop offline 15 minutes into the hour: timer keeps counting down.
        p = step(p, 900, false);
        assert_eq!(p, Phase::WaitTimer { remaining_secs: 2700 });
        p = step(p, 2600, false);
        assert_eq!(p, Phase::WaitTimer { remaining_secs: 100 });
        // Hour finishes while still offline -> stops timer and waits for internet.
        p = step(p, 100, false);
        assert_eq!(p, Phase::WaitForNetwork);
        // Stays quiet until internet returns.
        p = step(p, 300, false);
        assert_eq!(p, Phase::WaitForNetwork);
        // Internet returns -> checks immediately, then waits another hour.
        p = step(p, 15, true);
        assert_eq!(p, Phase::CheckNow);
        assert_eq!(after_check(), Phase::WaitTimer { remaining_secs: 3600 });
    }

    #[test]
    fn timer_expiry_while_online_checks_again() {
        let p = step(Phase::WaitTimer { remaining_secs: 10 }, 15, true);
        assert_eq!(p, Phase::CheckNow);
    }
}
