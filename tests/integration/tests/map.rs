//! The locations map through the real canister: an admin places a pin and
//! confirms they own or run the business Google lists there; others can't (#544).
//! The hover card reads today at a place (#549).
#![cfg(not(target_arch = "wasm32"))]
#![allow(dead_code)]

use candid::Principal;
use integration_tests::*;
use organization::api::*;
use organization::map_api::{MapView, PlaceTodayView};

fn owner() -> Principal {
    user("owner")
}
fn accountant() -> Principal {
    user("accountant")
}

#[test]
fn only_admins_confirm_they_own_a_place() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    call_update::<ApiResult<u64>>(
        &pic,
        id,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner: owner(),
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let company = call_update::<ApiResult<u64>>(
        &pic,
        id,
        owner(),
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
    let location = call_update::<ApiResult<u64>>(
        &pic,
        id,
        owner(),
        "create_unit",
        (NewUnit {
            legal_entity_id: company,
            kind: NodeKindKey::Location,
            name: "Location 1".into(),
            time_zone: "America/Chicago".into(),
            address: Some("1 Main St, Dallas, TX".into()),
        },),
    )
    .unwrap();
    call_update::<ApiResult<u64>>(
        &pic,
        id,
        owner(),
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: accountant(),
            role: RoleKey::Accountant,
            node_id: company,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    let place = "ChIJ_sample_place-1";
    call_update::<ApiResult<()>>(
        &pic,
        id,
        owner(),
        "set_map_pin",
        (location, 32_780_000i64, -96_800_000i64, true),
    )
    .unwrap();
    call_update::<ApiResult<()>>(&pic, id, owner(), "confirm_place_owner", (location, place))
        .unwrap();
    // Not an admin of the place, or not a Google place id: refused.
    assert!(call_update::<ApiResult<()>>(
        &pic,
        id,
        accountant(),
        "confirm_place_owner",
        (location, place)
    )
    .is_err());
    assert!(call_update::<ApiResult<()>>(
        &pic,
        id,
        owner(),
        "confirm_place_owner",
        (location, "not a place/../id")
    )
    .is_err());
    // A stranger is dropped before the call runs, or refused by it.
    let stranger = pic.update_call(
        id,
        user("stranger"),
        "confirm_place_owner",
        candid::encode_args((location, place)).unwrap(),
    );
    assert!(
        stranger.map_or(true, |b| candid::decode_one::<ApiResult<()>>(&b)
            .unwrap()
            .is_err())
    );
    // The hover card: the owner reads today at the place; a stranger can't (#549).
    let today =
        call_query::<ApiResult<PlaceTodayView>>(&pic, id, owner(), "place_today", (location,))
            .unwrap();
    assert_eq!(today.node_id, location);
    assert_eq!(today.sales_cents, None);
    assert_eq!(today.on_now, Some(0));
    assert!(call_query::<ApiResult<PlaceTodayView>>(
        &pic,
        id,
        user("stranger"),
        "place_today",
        (location,)
    )
    .is_err());
    let map = call_query::<ApiResult<MapView>>(&pic, id, owner(), "locations_map", ()).unwrap();
    assert!(map
        .pins
        .iter()
        .any(|p| p.node_id == location && p.alerts.is_empty()));
}
