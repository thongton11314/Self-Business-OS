//! Candid types for the Monday digest (#103) and its hourly timer.

use bos_core::digest as d;
use candid::CandidType;
use serde::Deserialize;

/// How often recipients' local times are checked.
pub const DIGEST_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Starts the hourly digest timer (on install and upgrade).
pub fn arm() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer_interval(DIGEST_INTERVAL, || async {
        if crate::frozen() {
            return;
        }
        let sent = crate::db::with_conn(|c| bos_core::with_tx(c, |tx| d::run(tx, crate::now_ns())));
        if matches!(sent, Ok(n) if n > 0) {
            crate::mailer::kick();
        }
    });
}

/// When the weekly digest goes out (0 is Monday; local hour).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DigestSettingsView {
    pub enabled: bool,
    pub weekday: u8,
    pub hour: u8,
}

impl From<d::Settings> for DigestSettingsView {
    fn from(v: d::Settings) -> Self {
        Self {
            enabled: v.enabled,
            weekday: v.weekday,
            hour: v.hour,
        }
    }
}
