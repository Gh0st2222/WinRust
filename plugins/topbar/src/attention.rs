//! Presentation of shell attention requests, independent of app-provided badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum Mode {
    Steady = 0,
    Blink = 1,
    Off = 2,
}

impl Mode {
    pub(super) fn from_opt(value: u32) -> Self {
        match value {
            1 => Self::Blink,
            2 => Self::Off,
            _ => Self::Steady,
        }
    }

    pub(super) fn lit(self, phase: bool) -> bool {
        match self {
            Self::Steady => true,
            Self::Blink => phase,
            Self::Off => false,
        }
    }

    pub(super) fn needs_timer(self, pending: bool) -> bool {
        pending && self == Self::Blink
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_and_off_ignore_the_timer_phase() {
        for phase in [false, true] {
            assert!(Mode::from_opt(0).lit(phase));
            assert!(!Mode::from_opt(2).lit(phase));
            assert_eq!(Mode::from_opt(1).lit(phase), phase);
        }
        assert_eq!(Mode::from_opt(u32::MAX), Mode::Steady);
    }

    #[test]
    fn timer_only_runs_for_pending_blink_requests() {
        for mode in [Mode::Steady, Mode::Blink, Mode::Off] {
            assert!(!mode.needs_timer(false));
            assert_eq!(mode.needs_timer(true), mode == Mode::Blink);
        }
    }
}
