//! Licenses and certifications (#587, board 94), through the guarded
//! endpoints: who may add and check them, what Riley sees on Me, and the
//! schedule warning that asks but never blocks; then flexible types (#706):
//! "Something else" on Me, HR keeping it, and merging it into another type.

#![cfg(not(target_arch = "wasm32"))]

use bos_core::localtime;
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::hiring_api::*;
use organization::licenses_api::*;
use organization::schedule_api::*;

const TZ: &str = "America/Chicago";

fn now_ns(pic: &pocket_ic::PocketIc) -> u64 {
    pic.get_time().as_nanos_since_unix_epoch()
}

#[test]
fn a_missing_license_warns_on_the_schedule_and_hr_checks_renewals() {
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

    // Only people who manage the company define a license type.
    let ty = LicenseTypeInput {
        id: None,
        company_id: company,
        name: "Nail technician (TDLR)".into(),
        for_place: false,
        archived: false,
        title_ids: vec![title],
        place_ids: vec![],
        for_business: None,
        any_of: None,
        group: None,
        issuer: None,
        short_name: None,
        expires: None,
        valid_months: None,
        remind_days: None,
        renew_note: None,
        photo: None,
        ask_issued_on: None,
    };
    assert!(update::<ApiResult<u64>>(&pic, id, riley, "save_license_type", (ty.clone(),)).is_err());
    let ty = update::<ApiResult<u64>>(&pic, id, owner, "save_license_type", (ty,)).unwrap();

    // Riley has none yet: they show as missing, and a shift asks first.
    let list =
        query::<ApiResult<LicensesView>>(&pic, id, owner, "licenses", (None::<u64>,)).unwrap();
    assert!(list
        .missing
        .iter()
        .any(|m| m.person_id == Some(person) && m.type_id == ty));
    let shift = |confirm| ShiftInputView {
        id: None,
        place_id: location,
        person_id: person,
        day: today.clone(),
        start_min: 600,
        end_min: 900,
        confirm_license: confirm,
    };
    let refused = update::<ApiResult<u64>>(&pic, id, owner, "save_shift", (shift(None),));
    assert!(matches!(&refused, Err(ApiError::Invalid(m)) if m.starts_with("license: No checked")));
    let shift_id =
        update::<ApiResult<u64>>(&pic, id, owner, "save_shift", (shift(Some(true)),)).unwrap();
    let week = query::<ApiResult<ScheduleWeekView>>(
        &pic,
        id,
        owner,
        "schedule_week",
        (location, today.clone()),
    )
    .unwrap();
    let s = week.shifts.iter().find(|s| s.id == shift_id).unwrap();
    assert!(s.license_warning.is_some());

    // Riley adds their own; it waits for HR, so the warning stays. The
    // number keeps only its last 4.
    let mine = LicenseInput {
        type_id: ty,
        person_id: Some(person),
        place_id: None,
        issuer: "TDLR".into(),
        number: "MAN-0012345678".into(),
        expires_on: Some("2099-06-30".into()),
        file_id: None,
        issued_on: None,
        new_type: None,
    };
    let lic = update::<ApiResult<u64>>(&pic, id, riley, "save_license", (mine,)).unwrap();
    let seen = query::<ApiResult<Vec<LicenseView>>>(&pic, id, riley, "my_licenses", ()).unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].number_last4, "5678");
    assert!(!seen[0].checked);
    // Staff see only their own in the list, never who else is missing, and
    // can't check their own.
    let theirs =
        query::<ApiResult<LicensesView>>(&pic, id, riley, "licenses", (None::<u64>,)).unwrap();
    assert!(theirs.missing.is_empty());
    assert!(theirs.licenses.iter().all(|l| l.person_id == Some(person)));
    assert!(update::<ApiResult<()>>(&pic, id, riley, "check_license", (lic,)).is_err());
    let week = query::<ApiResult<ScheduleWeekView>>(
        &pic,
        id,
        owner,
        "schedule_week",
        (location, today.clone()),
    )
    .unwrap();
    assert!(week
        .shifts
        .iter()
        .find(|s| s.id == shift_id)
        .unwrap()
        .license_warning
        .is_some());

    // HR checks it: the warning clears and Riley no longer shows as missing.
    update::<ApiResult<()>>(&pic, id, owner, "check_license", (lic,)).unwrap();
    let week = query::<ApiResult<ScheduleWeekView>>(
        &pic,
        id,
        owner,
        "schedule_week",
        (location, today.clone()),
    )
    .unwrap();
    assert!(week
        .shifts
        .iter()
        .find(|s| s.id == shift_id)
        .unwrap()
        .license_warning
        .is_none());
    let list =
        query::<ApiResult<LicensesView>>(&pic, id, owner, "licenses", (None::<u64>,)).unwrap();
    assert!(list.missing.is_empty());
    assert!(list.licenses.iter().any(|l| l.id == lic && l.checked));
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_shift",
        (ShiftInputView {
            start_min: 960,
            end_min: 1_200,
            ..shift(None)
        },),
    )
    .unwrap();

    // Flexible types (#706): Riley records a license nobody set up yet. It
    // makes a type for review; Riley can't keep or merge it; the owner folds
    // it into the TDLR type and the license moves with it.
    let other = LicenseInput {
        type_id: 0,
        person_id: Some(person),
        place_id: None,
        issuer: "Lash Academy".into(),
        number: "LA-4410".into(),
        expires_on: Some("2099-03-01".into()),
        file_id: None,
        issued_on: None,
        new_type: Some(NewLicenseType {
            company_id: company,
            name: "Lash extension certificate".into(),
            for_business: false,
        }),
    };
    let lash_license = update::<ApiResult<u64>>(&pic, id, riley, "save_license", (other,)).unwrap();
    let types =
        query::<ApiResult<Vec<LicenseTypeView>>>(&pic, id, owner, "license_types", (company,))
            .unwrap();
    let lash = types
        .iter()
        .find(|t| t.name == "Lash extension certificate")
        .unwrap();
    assert!(lash.review);
    assert_eq!(lash.remind_days, vec![60, 30, 7]);
    assert!(
        update::<ApiResult<u32>>(&pic, id, riley, "merge_license_types", (lash.id, ty)).is_err()
    );
    assert_eq!(
        update::<ApiResult<u32>>(&pic, id, owner, "merge_license_types", (lash.id, ty)).unwrap(),
        1
    );
    // Both of Riley's licenses are TDLR ones now (Me shows the later one);
    // the lash type is archived and says where they went.
    let lash_id = lash.id;
    let types =
        query::<ApiResult<Vec<LicenseTypeView>>>(&pic, id, owner, "license_types", (company,))
            .unwrap();
    assert_eq!(types.iter().find(|t| t.id == ty).unwrap().on_file, 2);
    let gone = types.iter().find(|t| t.id == lash_id).unwrap();
    assert!(gone.archived && gone.merged_into == Some(ty));
    let list =
        query::<ApiResult<LicensesView>>(&pic, id, owner, "licenses", (None::<u64>,)).unwrap();
    assert!(list
        .licenses
        .iter()
        .all(|l| l.id != lash_license || l.type_id == ty));
}
