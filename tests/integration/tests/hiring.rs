//! Hiring and offboarding through the canister (#77): a new hire who signs in
//! before their start date gets onboarding only, and a last day ends every
//! grant at local midnight, so the next call is denied.
#![cfg(not(target_arch = "wasm32"))]

use bos_core::hiring::local_midnight_ns;
use bos_core::localtime;
use candid::{encode_one, Principal};
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::hiring_api::*;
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
fn a_hire_starts_on_its_day_and_a_last_day_ends_access() {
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

    // The company's onboarding template (#591): HR or the owner save it, and
    // a hire gets its items with owners and due dates.
    let template = HrTemplateInput {
        company_id: company,
        job_title_id: None,
        kind: ChecklistKind::Onboarding,
        items: vec![
            HrTemplateItem {
                item: "Personal and tax details".into(),
                owner_role: "new_hire".into(),
                due_offset_days: Some(-1),
                needs_review: false,
                tag: None,
            },
            HrTemplateItem {
                item: "Equipment ready".into(),
                owner_role: "location_manager".into(),
                due_offset_days: Some(-1),
                needs_review: false,
                tag: None,
            },
        ],
    };
    // Someone with no access is turned away before the canister runs it.
    assert!(pic
        .update_call(
            id,
            newbie,
            "save_hr_template",
            encode_one(template.clone()).unwrap()
        )
        .is_err());
    update::<ApiResult<()>>(&pic, id, owner, "save_hr_template", (template,)).unwrap();
    let saved = query::<ApiResult<HrTemplateView>>(
        &pic,
        id,
        owner,
        "hr_template",
        (company, None::<u64>, ChecklistKind::Onboarding),
    )
    .unwrap();
    assert_eq!((saved.source.as_str(), saved.items.len()), ("company", 2));

    let today = localtime::local_date(now_ns(&pic), TZ);
    let start = localtime::add_days(&today, 3).unwrap();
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

    // Before the start date: onboarding only.
    let mine = query::<ApiResult<Option<MyOnboardingView>>>(&pic, id, newbie, "my_onboarding", ())
        .unwrap()
        .expect("onboarding");
    assert_eq!(mine.start_date, start);
    assert_eq!(mine.tasks.len(), 2);
    assert_eq!(
        mine.tasks[1].due_date,
        localtime::add_days(&start, -1),
        "due the day before the start"
    );
    let me = query::<ApiResult<Me>>(&pic, id, newbie, "whoami", ()).unwrap();
    assert!(me.grants.is_empty(), "no access in force yet");
    assert!(query::<ApiResult<Vec<NodeView>>>(&pic, id, newbie, "list_nodes", ()).is_err());
    // Their own checklist items work through the ingress filter before day one.
    let own = mine.tasks.iter().find(|t| t.by_new_hire).unwrap().id;
    update::<ApiResult<()>>(&pic, id, newbie, "set_hr_task", (own, true)).unwrap();
    // So does confirming their email (#592, board 92).
    let email = query::<ApiResult<organization::handover_api::MyEmailView>>(
        &pic,
        id,
        newbie,
        "my_email_status",
        (),
    )
    .unwrap();
    assert!(email.confirmed.is_none());
    assert_eq!(mine.job_title, None);
    assert!(mine.manager.is_some(), "the person who asked for the hire");
    assert!(mine.signed_in_at_ns.is_some(), "they joined by the link");
    // Other updates don't.
    assert!(pic
        .submit_call(id, newbie, "request_hire", encode_one(()).unwrap())
        .is_err());

    // From the start date: access is in force.
    set_ns(&pic, approved.starts_at_ns + 60_000_000_000);
    let me = query::<ApiResult<Me>>(&pic, id, newbie, "whoami", ()).unwrap();
    assert_eq!(me.grants.len(), 1);
    assert!(query::<ApiResult<Vec<NodeView>>>(&pic, id, newbie, "list_nodes", ()).is_ok());

    // A last day today: access ends at the next local midnight.
    let day = localtime::local_date(now_ns(&pic), TZ);
    let ends = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "record_last_day",
        (LastDayRequest {
            person_id: approved.person_id,
            last_day: day.clone(),
            reason: "Moving away".into(),
            leave_type: Some(LeaveType::Resigned),
        },),
    )
    .unwrap();
    assert_eq!(
        ends,
        local_midnight_ns(&localtime::add_days(&day, 1).unwrap(), TZ).unwrap()
    );
    assert!(query::<ApiResult<Vec<NodeView>>>(&pic, id, newbie, "list_nodes", ()).is_ok());
    // End access now (#591): denied at once, not at midnight; the leaver can't.
    assert!(update::<ApiResult<u32>>(
        &pic,
        id,
        newbie,
        "end_access_now",
        (approved.person_id, "Asked to leave".to_string()),
    )
    .is_err());
    let left = update::<ApiResult<u32>>(
        &pic,
        id,
        owner,
        "end_access_now",
        (approved.person_id, "Asked to leave".to_string()),
    )
    .unwrap();
    assert_eq!(left, 0);
    assert!(query::<ApiResult<Vec<NodeView>>>(&pic, id, newbie, "list_nodes", ()).is_err());
    set_ns(&pic, ends + 1_000_000_000);
    assert!(query::<ApiResult<Vec<NodeView>>>(&pic, id, newbie, "list_nodes", ()).is_err());
    assert!(pic
        .submit_call(id, newbie, "update_my_profile", encode_one(()).unwrap())
        .is_err());
    // The record stays, with the offboarding checklist.
    let lists =
        query::<ApiResult<HrChecklists>>(&pic, id, owner, "hr_checklists", (approved.person_id,))
            .unwrap();
    assert_eq!(lists.last_day.unwrap().last_day, day);
    assert!(lists
        .tasks
        .iter()
        .any(|t| t.kind == ChecklistKind::Offboarding));
    let _: Principal = newbie;
}
