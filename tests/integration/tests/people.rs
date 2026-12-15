//! Team directory, job records and "Me" through the canister (#76).
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::people_api::*;

use candid::Principal;
use integration_tests::{call_query as query, call_update as update};

fn grant(
    pic: &pocket_ic::PocketIc,
    id: Principal,
    by: Principal,
    who: Principal,
    role: RoleKey,
    node: u64,
) {
    update::<ApiResult<u64>>(
        pic,
        id,
        by,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: who,
            role,
            node_id: node,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
}

fn job(company: u64, location: Option<u64>) -> JobInputView {
    JobInputView {
        id: None,
        person_id: 0,
        company_id: company,
        location_id: location,
        job_title_id: None,
        manager_id: None,
        start_date: "2026-01-05".into(),
        end_date: None,
        pay_type: PayTypeKey::Hourly,
        remote: None,
    }
}

fn person(name: &str, job: JobInputView, principal: Option<Principal>) -> PersonInputView {
    PersonInputView {
        id: None,
        display_name: name.into(),
        work_email: None,
        work_phone: None,
        principal: principal.map(|p| p.to_text()),
        personal: Some(PersonalView {
            legal_name: Some(format!("{name} Legal")),
            emergency_name: None,
            emergency_phone: None,
        }),
        first_job: Some(job),
    }
}

#[test]
fn hr_builds_the_directory_managers_see_their_location_and_staff_see_themselves() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    update::<ApiResult<u64>>(
        &pic,
        id,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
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
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let loc = |name: &str| {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "create_unit",
            (NewUnit {
                legal_entity_id: company,
                kind: NodeKindKey::Location,
                name: name.into(),
                time_zone: "America/Chicago".into(),
                address: None,
            },),
        )
        .unwrap()
    };
    let (north, south) = (loc("North"), loc("South"));
    let (hr, manager, staff) = (user("hr"), user("manager"), user("staff"));
    grant(&pic, id, owner, hr, RoleKey::HrManager, company);
    grant(&pic, id, owner, manager, RoleKey::LocationManager, north);
    grant(&pic, id, owner, staff, RoleKey::Staff, north);

    let ann = update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (person("Ann", job(company, Some(north)), Some(staff)),),
    )
    .unwrap();
    update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (person("Bao", job(company, Some(south)), None),),
    )
    .unwrap();
    // A location manager can't add people.
    assert!(matches!(
        update::<ApiResult<u64>>(
            &pic,
            id,
            manager,
            "save_person",
            (person("Cam", job(company, Some(north)), None),),
        ),
        Err(ApiError::Denied(_))
    ));

    let all =
        query::<ApiResult<Vec<PersonView>>>(&pic, id, hr, "list_people", (None::<u64>,)).unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|p| p.personal.is_none()));
    let mine =
        query::<ApiResult<Vec<PersonView>>>(&pic, id, manager, "list_people", (None::<u64>,))
            .unwrap();
    assert_eq!(
        mine.iter()
            .map(|p| p.display_name.as_str())
            .collect::<Vec<_>>(),
        ["Ann"]
    );
    let seen = query::<ApiResult<PersonView>>(&pic, id, manager, "get_person", (ann,)).unwrap();
    assert!(seen.personal.is_none());
    let full = query::<ApiResult<PersonView>>(&pic, id, hr, "get_person", (ann,)).unwrap();
    assert_eq!(
        full.personal.unwrap().legal_name.as_deref(),
        Some("Ann Legal")
    );

    // Staff: the directory shows only themselves; and their own profile.
    let own = query::<ApiResult<Vec<PersonView>>>(&pic, id, staff, "list_people", (None::<u64>,))
        .unwrap();
    assert_eq!(own.iter().map(|p| p.id).collect::<Vec<_>>(), [ann]);
    let me = query::<ApiResult<MyProfileView>>(&pic, id, staff, "my_profile", ()).unwrap();
    assert_eq!(me.person.as_ref().map(|p| p.id), Some(ann));
    update::<ApiResult<()>>(
        &pic,
        id,
        staff,
        "update_my_profile",
        (MyProfileUpdate {
            display_name: Some("Annie".into()),
            work_phone: Some("555 0100".into()),
            personal: None,
            prefs: PrefsView {
                language: LanguageKey::Vietnamese,
                theme: ThemeKey::Dark,
                time_zone: Some("America/Los_Angeles".into()),
            },
        },),
    )
    .unwrap();
    let me = query::<ApiResult<MyProfileView>>(&pic, id, staff, "my_profile", ()).unwrap();
    assert_eq!(me.person.unwrap().display_name, "Annie");
    assert_eq!(me.prefs.theme, ThemeKey::Dark);

    // Anonymous callers get nothing.
    assert!(
        query::<ApiResult<MyProfileView>>(&pic, id, Principal::anonymous(), "my_profile", ())
            .is_err()
    );
}
