//! Announcements through the canister (#628, decision 0081): a location
//! manager sends news to their own place, the person there sees it on Today and
//! confirms they read it, and the sender sees the count.
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::{call_query as query, call_update as update, *};
use organization::announcements_api::*;
use organization::api::*;
use organization::people_api::*;
use pocket_ic::PocketIc;

const TZ: &str = "America/Chicago";
/// 2026-12-16, noon in Chicago.
const NOON_DEC_16: u64 = 1_797_444_000_000_000_000;

fn grant(pic: &PocketIc, id: Principal, by: Principal, who: Principal, role: RoleKey, node: u64) {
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

fn person(name: &str, company: u64, place: u64, principal: Option<Principal>) -> PersonInputView {
    PersonInputView {
        id: None,
        display_name: name.into(),
        work_email: None,
        work_phone: None,
        principal: principal.map(|p| p.to_text()),
        personal: None,
        first_job: Some(JobInputView {
            id: None,
            person_id: 0,
            company_id: company,
            location_id: Some(place),
            job_title_id: None,
            manager_id: None,
            start_date: "2026-01-05".into(),
            end_date: None,
            pay_type: PayTypeKey::Hourly,
            remote: None,
        }),
    }
}

fn draft(title: &str, places: Vec<u64>) -> AnnouncementDraft {
    AnnouncementDraft {
        id: None,
        title: title.into(),
        body: "Gloves on for every pedicure.".into(),
        ask_read: true,
        notify: false,
        show_until: "2026-12-30".into(),
        audience: AudienceView {
            companies: vec![],
            places,
            job_titles: vec![],
        },
    }
}

#[test]
fn a_manager_tells_their_place_and_staff_confirm_they_read_it() {
    let pic = new_pic();
    pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(NOON_DEC_16));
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
                time_zone: TZ.into(),
                address: None,
            },),
        )
        .unwrap()
    };
    let (north, south) = (loc("North"), loc("South"));
    let (manager, ann, bao) = (user("manager"), user("ann"), user("bao"));
    grant(&pic, id, owner, manager, RoleKey::LocationManager, north);
    grant(&pic, id, owner, ann, RoleKey::Staff, north);
    grant(&pic, id, owner, bao, RoleKey::Staff, south);
    for (name, place, who) in [("Ann", north, ann), ("Bao", south, bao)] {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "save_person",
            (person(name, company, place, Some(who)),),
        )
        .unwrap();
    }

    // Staff can't send, and a manager can't reach another place.
    assert!(matches!(
        update::<ApiResult<u64>>(
            &pic,
            id,
            ann,
            "save_announcement",
            (draft("Hi", vec![north]),)
        ),
        Err(ApiError::Denied(_))
    ));
    assert!(matches!(
        update::<ApiResult<u64>>(
            &pic,
            id,
            manager,
            "save_announcement",
            (draft("Hi", vec![south]),)
        ),
        Err(ApiError::Denied(_))
    ));

    let reach = query::<ApiResult<u32>>(
        &pic,
        id,
        manager,
        "announcement_reach",
        (AudienceView {
            companies: vec![],
            places: vec![north],
            job_titles: vec![],
        },),
    )
    .unwrap();
    assert_eq!(reach, 1);
    let news = update::<ApiResult<u64>>(
        &pic,
        id,
        manager,
        "save_announcement",
        (draft("New glove rule", vec![north]),),
    )
    .unwrap();
    // A draft isn't shown to anyone yet.
    assert!(
        query::<ApiResult<Vec<MyAnnouncementView>>>(&pic, id, ann, "my_announcements", ())
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        update::<ApiResult<u32>>(&pic, id, manager, "send_announcement", (news,)).unwrap(),
        1
    );

    let mine =
        query::<ApiResult<Vec<MyAnnouncementView>>>(&pic, id, ann, "my_announcements", ()).unwrap();
    assert_eq!(mine.len(), 1);
    assert!(!mine[0].read && mine[0].title == "New glove rule");
    assert!(
        query::<ApiResult<Vec<MyAnnouncementView>>>(&pic, id, bao, "my_announcements", ())
            .unwrap()
            .is_empty()
    );
    // Bao isn't in the audience, so can't mark it read.
    assert!(update::<ApiResult<()>>(&pic, id, bao, "read_announcement", (news,)).is_err());

    update::<ApiResult<()>>(&pic, id, ann, "read_announcement", (news,)).unwrap();
    let mine =
        query::<ApiResult<Vec<MyAnnouncementView>>>(&pic, id, ann, "my_announcements", ()).unwrap();
    assert!(mine[0].read);
    let list =
        query::<ApiResult<Vec<AnnouncementView>>>(&pic, id, manager, "announcements", ()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].read_count, list[0].audience_count), (1, 1));
    assert!(list[0].sent && !list[0].can_remind);
}
