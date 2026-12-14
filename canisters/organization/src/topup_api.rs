//! Automatic cycle top-up (#331; board 41, decision 0039): Candid types, the
//! hourly check and the two calls it makes.
//!
//! The canister's own ICP account (its principal, default subaccount) is
//! funded by the owner. The only transfer this code makes goes to the cycles
//! minting canister's top-up account for this canister, followed by
//! `notify_top_up`; the plan, limits and records live in
//! `bos_core::cycle_topup`.

use bos_core::cycle_topup as t;
use candid::{CandidType, Nat, Principal};
use serde::Deserialize;

/// The ICP ledger.
pub const LEDGER: &str = "ryjl3-tyaaa-aaaaa-aaaba-cai";
/// The cycles minting canister.
pub const CMC: &str = "rkp4c-7iaaa-aaaaa-aaaca-cai";
/// How often the check runs.
pub const INTERVAL: std::time::Duration = std::time::Duration::from_secs(60 * 60);

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TopUpSettings {
    pub enabled: bool,
    pub threshold_days: u32,
    pub amount_e8s: u64,
    pub monthly_limit_e8s: u64,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopUpEventKind {
    Pending,
    Done,
    Skip,
    Fail,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TopUpEventView {
    pub at_ns: u64,
    pub kind: TopUpEventKind,
    pub amount_e8s: u64,
    pub block_index: Option<u64>,
    pub cycles: Option<Nat>,
    pub reason: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TopUpView {
    pub settings: TopUpSettings,
    /// The account the owner sends ICP to: this canister's principal.
    pub account: Principal,
    pub spent_this_month_e8s: u64,
    pub history: Vec<TopUpEventView>,
}

impl From<t::Settings> for TopUpSettings {
    fn from(s: t::Settings) -> Self {
        Self {
            enabled: s.enabled,
            threshold_days: s.threshold_days,
            amount_e8s: s.amount_e8s,
            monthly_limit_e8s: s.monthly_limit_e8s,
        }
    }
}

impl From<TopUpSettings> for t::Settings {
    fn from(s: TopUpSettings) -> Self {
        Self {
            enabled: s.enabled,
            threshold_days: s.threshold_days,
            amount_e8s: s.amount_e8s,
            monthly_limit_e8s: s.monthly_limit_e8s,
        }
    }
}

pub fn view(o: t::Overview, account: Principal) -> TopUpView {
    TopUpView {
        settings: o.settings.into(),
        account,
        spent_this_month_e8s: o.spent_this_month_e8s,
        history: o
            .history
            .into_iter()
            .map(|e| TopUpEventView {
                at_ns: e.at_ns,
                kind: match e.kind {
                    t::EventKind::Pending => TopUpEventKind::Pending,
                    t::EventKind::Done => TopUpEventKind::Done,
                    t::EventKind::Skip => TopUpEventKind::Skip,
                    t::EventKind::Fail => TopUpEventKind::Fail,
                },
                amount_e8s: e.amount_e8s,
                block_index: e.block_index,
                cycles: e.cycles.map(Nat::from),
                reason: e.reason,
            })
            .collect(),
    }
}

// ---------------------------------------------------------------- ledger and CMC types

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct Account {
    pub owner: Principal,
    pub subaccount: Option<Vec<u8>>,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct TransferArg {
    pub from_subaccount: Option<Vec<u8>>,
    pub to: Account,
    pub amount: Nat,
    pub fee: Option<Nat>,
    pub memo: Option<Vec<u8>>,
    pub created_at_time: Option<u64>,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub enum TransferError {
    BadFee { expected_fee: Nat },
    BadBurn { min_burn_amount: Nat },
    InsufficientFunds { balance: Nat },
    TooOld,
    CreatedInFuture { ledger_time: u64 },
    TemporarilyUnavailable,
    Duplicate { duplicate_of: Nat },
    GenericError { error_code: Nat, message: String },
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct NotifyTopUpArg {
    pub block_index: u64,
    pub canister_id: Principal,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub enum NotifyError {
    Refunded {
        reason: String,
        block_index: Option<u64>,
    },
    InvalidTransaction(String),
    TransactionTooOld(u64),
    Processing,
    Other {
        error_code: u64,
        error_message: String,
    },
}

/// The transfer to the cycles minting canister for this canister's cycles.
pub fn transfer_arg(me: Principal, amount_e8s: u64, now_ns: u64) -> TransferArg {
    TransferArg {
        from_subaccount: None,
        to: Account {
            owner: Principal::from_text(CMC).expect("CMC id"),
            subaccount: Some(t::cmc_subaccount(me.as_slice()).to_vec()),
        },
        amount: Nat::from(amount_e8s),
        fee: Some(Nat::from(t::FEE_E8S)),
        memo: Some(t::TOPUP_MEMO.to_le_bytes().to_vec()),
        // Ledger deduplication: a retried call with the same time is refused
        // as a duplicate, never paid twice.
        created_at_time: Some(now_ns),
    }
}

#[cfg(target_arch = "wasm32")]
fn nat_u64(n: &Nat) -> u64 {
    u64::try_from(n.0.clone()).unwrap_or(u64::MAX)
}

/// Starts the hourly check (on install and upgrade).
pub fn arm() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer_interval(INTERVAL, || async {
        run().await;
    });
}

/// One check: plan, then at most one transfer and one notify.
#[cfg(target_arch = "wasm32")]
async fn run() {
    use ic_cdk::call::Call;
    let me = ic_cdk::api::canister_self();
    let now = crate::now_ns();
    let cycles = ic_cdk::api::canister_cycle_balance();
    let days = crate::db::with_conn(|c| bos_core::ops::outlook(c, now, cycles))
        .ok()
        .and_then(|(_, d)| d);
    let enabled = crate::db::with_conn(|c| bos_core::cycle_topup::load(c))
        .map(|s| s.enabled)
        .unwrap_or(false);
    if !enabled {
        return;
    }
    let ledger = Principal::from_text(LEDGER).expect("ledger id");
    let cmc = Principal::from_text(CMC).expect("CMC id");
    let balance = match Call::bounded_wait(ledger, "icrc1_balance_of")
        .with_arg(Account {
            owner: me,
            subaccount: None,
        })
        .await
    {
        Ok(r) => r.candid::<Nat>().map(|n| nat_u64(&n)).unwrap_or(0),
        Err(_) => return,
    };
    let plan = match crate::db::with_conn(|c| bos_core::cycle_topup::plan(c, now, days, balance)) {
        Ok(p) => p,
        Err(_) => return,
    };
    let record = |f: &dyn Fn(&bos_core::rusqlite::Connection) -> bos_core::CoreResult<()>| {
        let _ = crate::db::with_conn(|c| bos_core::with_tx(c, |tx| f(tx)));
    };
    let block = match plan {
        t::Plan::Nothing => return,
        t::Plan::Skip { reason } => {
            record(&|tx| t::record_skip(tx, now, &reason).map(|_| ()));
            return;
        }
        t::Plan::Notify { block_index, .. } => block_index,
        t::Plan::TopUp { amount_e8s } => {
            let reply = Call::bounded_wait(ledger, "icrc1_transfer")
                .with_arg(transfer_arg(me, amount_e8s, now))
                .await;
            let result = reply.map_err(|e| format!("{e:?}")).and_then(|r| {
                r.candid::<Result<Nat, TransferError>>()
                    .map_err(|e| e.to_string())
            });
            match result {
                Ok(Ok(b)) => {
                    let b = nat_u64(&b);
                    record(&|tx| t::record_transfer(tx, now, amount_e8s, b));
                    b
                }
                Ok(Err(e)) => {
                    let m = format!("{e:?}");
                    record(&|tx| t::record_failure(tx, now, "transfer", &m));
                    return;
                }
                Err(m) => {
                    // Unknown outcome: the ledger may still have taken it. The
                    // same created_at_time makes a retry a duplicate, so record
                    // and let the owner look.
                    record(&|tx| t::record_failure(tx, now, "transfer", &m));
                    return;
                }
            }
        }
    };
    let reply = Call::unbounded_wait(cmc, "notify_top_up")
        .with_arg(NotifyTopUpArg {
            block_index: block,
            canister_id: me,
        })
        .await;
    let result = reply.map_err(|e| format!("{e:?}")).and_then(|r| {
        r.candid::<Result<Nat, NotifyError>>()
            .map_err(|e| e.to_string())
    });
    match result {
        Ok(Ok(c)) => {
            let c = u128::try_from(c.0).unwrap_or(u128::MAX);
            record(&|tx| t::record_done(tx, now, block, c));
        }
        Ok(Err(NotifyError::Processing)) => {
            record(&|tx| t::record_failure(tx, now, "notify", "still processing"));
        }
        Ok(Err(
            e @ (NotifyError::Refunded { .. }
            | NotifyError::InvalidTransaction(_)
            | NotifyError::TransactionTooOld(_)),
        )) => {
            let m = format!("{e:?}");
            record(&|tx| t::close_pending(tx, now, block, &m));
        }
        Ok(Err(e)) => {
            let m = format!("{e:?}");
            record(&|tx| t::record_failure(tx, now, "notify", &m));
        }
        Err(m) => record(&|tx| t::record_failure(tx, now, "notify", &m)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_transfer_pays_only_the_cmc_for_this_canister() {
        let me = Principal::from_text("xp3jw-ot777-77777-aaaaa-cai").unwrap();
        let a = transfer_arg(me, 50_000_000, 7);
        assert_eq!(a.to.owner.to_text(), CMC);
        let sub = a.to.subaccount.unwrap();
        assert_eq!(sub[0] as usize, me.as_slice().len());
        assert_eq!(&sub[1..=me.as_slice().len()], me.as_slice());
        assert_eq!(&a.memo.unwrap()[..], &1_347_768_404u64.to_le_bytes());
        assert_eq!(a.from_subaccount, None);
        assert_eq!(a.created_at_time, Some(7));
    }
}
