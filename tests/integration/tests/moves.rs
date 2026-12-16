//! Moving a person to another place through the canister (#524, decision
//! 0069): access ends at the old place and starts at the new one at the same
//! local midnight, both jobs stay linked, and a move can be cancelled before it.
#![cfg(not(target_arch = "wasm32"))]

use bos_core::hiring::local_midnight_ns;
use bos_core::localtime;
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::hiring_api::*;
use organization::moves_api::*;
use organization::people_api::*;
use pocket_ic::PocketIc;

const TZ: &str = "America/Chicago";

fn now_ns(pic: &PocketIc) -> u64 {
    pic.get_time().as_nanos_since_unix_epoch()
}

fn set_ns(pic: &PocketIc, ns: u64) {
    pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(ns));
    pic.tick();
}

#[test]
fn access_moves_at_midnight_and_a_move_can_be_cancelled() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let newbie = user("newbie");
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
    let other = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_unit",
        (NewUnit {
            legal_entity_id: company,
            kind: NodeKindKey::Location,
            name: "Location 2".into(),
            time_zone: TZ.into(),
            address: None,
        },),
    )
    .unwrap();

    let today = localtime::local_date(now_ns(&pic), TZ);
    let start = localtime::add_days(&today, 1).unwrap();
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
            job_title_id: None,
            role: RoleKey::Staff,
            pay_type: PayTypeKey::Hourly,
            pay_cents: 1_800,
            start_date: start.clone(),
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
    assert_eq!(
        approved.starts_at_ns,
        local_midnight_ns(&start, TZ).unwrap()
    );
    let code = approved.invite.code.clone().unwrap();
    let held = update::<ApiResult<JoinedTeam>>(&pic, id, newbie, "redeem_invite", (code,)).unwrap();
    // A link with no email waits for a manager to let the person in (#394).
    assert_eq!(held.waiting, Some(true));
    update::<ApiResult<JoinedTeam>>(&pic, id, owner, "let_in_invite", (approved.invite.id,))
        .unwrap();

    set_ns(&pic, approved.starts_at_ns + 60_000_000_000);
    let places = |pic: &PocketIc| -> Vec<u64> {
        query::<ApiResult<Me>>(pic, id, newbie, "whoami", ())
            .unwrap()
            .grants
            .into_iter()
            .map(|g| g.node_id)
            .collect()
    };
    assert_eq!(places(&pic), vec![location]);
    let job = query::<ApiResult<PersonView>>(&pic, id, owner, "get_person", (approved.person_id,))
        .unwrap()
        .jobs[0]
        .id;
    let today = localtime::local_date(now_ns(&pic), TZ);
    let first = localtime::add_days(&today, 2).unwrap();
    let req = MoveRequest {
        job_id: job,
        company_id: company,
        location_id: Some(other),
        first_day: first.clone(),
        job_title_id: None,
        manager_id: None,
        reason: Some("Needs cover".into()),
    };
    // The person can't move themselves.
    assert!(update::<ApiResult<u64>>(&pic, id, newbie, "move_person", (req.clone(),)).is_err());
    let plan =
        query::<ApiResult<MovePlanView>>(&pic, id, owner, "preview_move", (req.clone(),)).unwrap();
    assert_eq!(plan.moves_at_ns, local_midnight_ns(&first, TZ).unwrap());
    assert_eq!(plan.access_moving, vec!["staff".to_string()]);

    // Scheduled, then cancelled: nothing changes.
    let mv = update::<ApiResult<u64>>(&pic, id, owner, "move_person", (req.clone(),)).unwrap();
    update::<ApiResult<()>>(&pic, id, owner, "cancel_move", (mv,)).unwrap();
    set_ns(&pic, plan.moves_at_ns + 60_000_000_000);
    assert_eq!(
        places(&pic),
        vec![location],
        "a cancelled move leaves access where it was"
    );

    // Scheduled again for a later day: access switches at that midnight.
    let today = localtime::local_date(now_ns(&pic), TZ);
    let first = localtime::add_days(&today, 1).unwrap();
    let req = MoveRequest {
        first_day: first.clone(),
        ..req
    };
    update::<ApiResult<u64>>(&pic, id, owner, "move_person", (req,)).unwrap();
    let midnight = local_midnight_ns(&first, TZ).unwrap();
    set_ns(&pic, midnight - 60_000_000_000);
    assert_eq!(
        places(&pic),
        vec![location],
        "the whole last day still works"
    );
    set_ns(&pic, midnight + 1);
    assert_eq!(
        places(&pic),
        vec![other],
        "from midnight, only the new place"
    );
    let person =
        query::<ApiResult<PersonView>>(&pic, id, owner, "get_person", (approved.person_id,))
            .unwrap();
    assert_eq!(person.jobs.len(), 2, "both jobs stay");
    let moves =
        query::<ApiResult<Vec<MoveView>>>(&pic, id, owner, "person_moves", (approved.person_id,))
            .unwrap();
    assert_eq!(moves.len(), 2);
    assert!(moves[0].to_job_id.is_some() && !moves[0].can_cancel);
    assert!(moves[1].cancelled);
}
