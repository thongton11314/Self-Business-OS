//! Pay and job changes with a date (#589, board 96), through the guarded
//! endpoints: who may ask and approve, the range chip a manager sees, a change
//! dated today applying at once, and the person's own view without figures.

#![cfg(not(target_arch = "wasm32"))]

use bos_core::localtime;
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::hiring_api::*;
use organization::job_changes_api::*;
use organization::people_api::*;

const TZ: &str = "America/Chicago";

fn now_ns(pic: &pocket_ic::PocketIc) -> u64 {
    pic.get_time().as_nanos_since_unix_epoch()
}

#[test]
fn a_raise_inside_the_range_is_approved_and_applies_on_its_date() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let riley = user("riley");
    update::<ApiResult<u64>>(
        &pic,
        id,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Sample Org".into(),
            time_zone: TZ.into(),
        },),
    )
    .unwrap();
    let company = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_legal_entity",
        (NewLegalEntity {
            name: "Company A".into(),
            entity_type: EntityTypeKey::Company,
            tax_id: None,
            fiscal_year_start_month: 1,
            basis: BasisKey::Accrual,
            time_zone: TZ.into(),
        },),
    )
    .unwrap();
    let location = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_unit",
        (NewUnit {
            legal_entity_id: company,
            kind: NodeKindKey::Location,
            name: "Location 1".into(),
            time_zone: TZ.into(),
            address: None,
        },),
    )
    .unwrap();

    let title = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_job_title",
        (JobTitleView {
            id: None,
            name: "Nail technician".into(),
            pay_type: PayTypeKey::Hourly,
            pay_min_cents: Some(1_500),
            pay_max_cents: Some(2_500),
            billable: false,
            bill_rate_cents: None,
            cost_rate_cents: None,
            default_role: RoleKey::Staff,
            archived: false,
        },),
    )
    .unwrap();

    // Riley starts today as a nail technician.
    let today = localtime::local_date(now_ns(&pic), TZ);
    let hire = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "request_hire",
        (HireRequestInput {
            company_id: company,
            location_id: Some(location),
            person_id: None,
            display_name: "Riley New".into(),
            email: None,
            job_title_id: Some(title),
            role: RoleKey::Staff,
            pay_type: PayTypeKey::Hourly,
            pay_cents: 1_800,
            start_date: today.clone(),
        },),
    )
    .unwrap();
    let approved = update::<ApiResult<HireApproved>>(
        &pic,
        id,
        owner,
        "approve_hire",
        (
            hire,
            "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io".to_string(),
        ),
    )
    .unwrap();
    let code = approved.invite.code.clone().unwrap();
    update::<ApiResult<JoinedTeam>>(&pic, id, riley, "redeem_invite", (code,)).unwrap();
    update::<ApiResult<JoinedTeam>>(&pic, id, owner, "let_in_invite", (approved.invite.id,))
        .unwrap();
    let person = approved.person_id;
    let people =
        query::<ApiResult<Vec<PersonView>>>(&pic, id, owner, "list_people", (None::<u64>,))
            .unwrap();
    let job = people
        .iter()
        .find(|p| p.id == person)
        .unwrap()
        .jobs
        .iter()
        .find(|j| j.current)
        .unwrap()
        .id;

    // The range chip: a manager learns only inside or outside.
    let band = |cents: u64| {
        query::<ApiResult<ChangeBand>>(
            &pic,
            id,
            owner,
            "job_change_band",
            (job, None::<u64>, None::<PayTypeKey>, cents),
        )
        .unwrap()
    };
    assert!(matches!(band(2_000), ChangeBand::Inside));
    assert!(matches!(band(3_000), ChangeBand::Outside));
    assert!(query::<ApiResult<ChangeBand>>(
        &pic,
        id,
        riley,
        "job_change_band",
        (job, None::<u64>, None::<PayTypeKey>, 2_000u64),
    )
    .is_err());

    // Staff can't ask for a change, even their own.
    let version = query::<ApiResult<u32>>(&pic, id, owner, "hr_key_version", (company,)).unwrap();
    let ask = JobChangeInput {
        job_id: job,
        kind: ChangeKindKey::Pay,
        effective_date: today.clone(),
        reason: "Six months in".into(),
        new_title_id: None,
        new_pay_type: None,
        new_pay: Some(NewPayInput {
            cents: 2_000,
            hr_version: version,
            ciphertext: vec![7; 64],
        }),
    };
    assert!(
        update::<ApiResult<u64>>(&pic, id, riley, "request_job_change", (ask.clone(),)).is_err()
    );
    let change = update::<ApiResult<u64>>(&pic, id, owner, "request_job_change", (ask,)).unwrap();

    let waiting =
        query::<ApiResult<Vec<JobChangeRequestView>>>(&pic, id, owner, "waiting_job_changes", ())
            .unwrap();
    let w = waiting.iter().find(|c| c.id == change).unwrap();
    assert!(matches!(w.band, ChangeBand::Inside));
    assert!(!w.needs_owner);
    assert!(w.pay_ciphertext.is_some());

    // Approving a pay change needs the record sealed in the approver's browser.
    let no_seal = update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "decide_job_change",
        (change, true, String::new(), None::<ApplySealedInput>),
    );
    assert!(no_seal.is_err());
    assert!(update::<ApiResult<()>>(
        &pic,
        id,
        riley,
        "decide_job_change",
        (change, true, String::new(), None::<ApplySealedInput>),
    )
    .is_err());
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "decide_job_change",
        (
            change,
            true,
            String::new(),
            Some(ApplySealedInput {
                hr_version: version,
                hr_ciphertext: vec![1; 64],
                self_ciphertext: vec![2; 64],
                base_ns: 0,
                history_ciphertext: vec![3; 64],
            }),
        ),
    )
    .unwrap();

    // Dated today, so it is already in effect; Riley sees it without figures.
    let mine = query::<ApiResult<Vec<JobChangeRequestView>>>(
        &pic,
        id,
        riley,
        "person_job_changes",
        (person,),
    )
    .unwrap();
    let m = mine.iter().find(|c| c.id == change).unwrap();
    assert!(matches!(m.status, ChangeStatus::Applied));
    assert!(m.pay_ciphertext.is_none() && m.history_ciphertext.is_none());
    let history =
        query::<ApiResult<Vec<HistoryEventView>>>(&pic, id, owner, "person_history", (person,))
            .unwrap();
    assert!(history
        .iter()
        .any(|e| matches!(e.kind, HistoryEventKind::PayChange) && e.change_id == Some(change)));
}
