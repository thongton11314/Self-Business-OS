//! Onboarding documents signed on the phone (#588, board 95), through the
//! guarded endpoints: a new hire reads and signs before day one, and nothing
//! else of HR's opens to them; managers see signed or not, never the copy.

#![cfg(not(target_arch = "wasm32"))]

use bos_core::localtime;
use candid::encode_args;
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::hiring_api::*;
use organization::hr_docs_api::*;

const TZ: &str = "America/Chicago";

fn now_ns(pic: &pocket_ic::PocketIc) -> u64 {
    pic.get_time().as_nanos_since_unix_epoch()
}

#[test]
fn a_new_hire_signs_before_day_one_and_sees_nothing_else() {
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
            pay_min_cents: None,
            pay_max_cents: None,
            billable: false,
            bill_rate_cents: None,
            cost_rate_cents: None,
            default_role: RoleKey::Staff,
            archived: false,
        },),
    )
    .unwrap();

    // Riley starts next week as a nail technician.
    let today = localtime::local_date(now_ns(&pic), TZ);
    let start = localtime::add_days(&today, 7).unwrap();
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
    let code = approved.invite.code.clone().unwrap();
    update::<ApiResult<JoinedTeam>>(&pic, id, riley, "redeem_invite", (code,)).unwrap();
    update::<ApiResult<JoinedTeam>>(&pic, id, owner, "let_in_invite", (approved.invite.id,))
        .unwrap();
    let person = approved.person_id;

    // The owner writes a tips policy for nail technicians.
    let doc = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_hr_doc",
        (HrDocInput {
            id: None,
            company_id: company,
            name: "Tips policy".into(),
            kind: HrDocKind::Sign,
            archived: false,
            title_ids: vec![title],
        },),
    )
    .unwrap();
    let version = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "publish_hr_doc",
        (doc, "Tips are pooled and paid weekly.".to_string()),
    )
    .unwrap();

    // Before day one Riley lists and signs their own documents.
    let mine = query::<ApiResult<Vec<PersonHrDocView>>>(&pic, id, riley, "my_hr_docs", ()).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(
        mine[0].body.as_deref(),
        Some("Tips are pooled and paid weekly.")
    );
    let sig = update::<ApiResult<u64>>(
        &pic,
        id,
        riley,
        "sign_hr_doc",
        (version, "Riley New".to_string()),
    )
    .unwrap();
    let pdf = update::<ApiResult<Vec<u8>>>(&pic, id, riley, "signed_hr_doc_pdf", (sig,)).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    // HR's lists and the person pages stay shut until the start date: the
    // ingress filter refuses them before the canister runs.
    for (method, args) in [
        ("hr_docs", encode_args((company,)).unwrap()),
        ("person_hr_docs", encode_args((person,)).unwrap()),
        (
            "publish_hr_doc",
            encode_args((doc, "Mine now".to_string())).unwrap(),
        ),
    ] {
        assert!(
            pic.update_call(id, riley, method, args).is_err(),
            "{method} let a new hire in"
        );
    }
    let mine = query::<ApiResult<Vec<PersonHrDocView>>>(&pic, id, riley, "my_hr_docs", ()).unwrap();
    assert_eq!(mine[0].state, HrDocState::Signed);
    // The owner sees it signed, with the copy.
    let theirs =
        query::<ApiResult<Vec<PersonHrDocView>>>(&pic, id, owner, "person_hr_docs", (person,))
            .unwrap();
    assert_eq!(theirs[0].state, HrDocState::Signed);
    assert_eq!(theirs[0].signature_id, Some(sig));
    update::<ApiResult<Vec<u8>>>(&pic, id, owner, "signed_hr_doc_pdf", (sig,)).unwrap();
}
