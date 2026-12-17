//! Keys, cards and equipment each person holds (#586, board 93), through the
//! guarded endpoints: who may hand out, read and close them, and the hand-back
//! rows a last day makes.

#![cfg(not(target_arch = "wasm32"))]

use bos_core::localtime;
use candid::encode_args;
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::hiring_api::*;
use organization::holdings_api::*;

const TZ: &str = "America/Chicago";

fn now_ns(pic: &pocket_ic::PocketIc) -> u64 {
    pic.get_time().as_nanos_since_unix_epoch()
}

#[test]
fn items_are_handed_out_confirmed_and_handed_back_on_the_last_day() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let riley = user("riley");
    let stranger = user("stranger");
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

    // Riley starts today.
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
            job_title_id: None,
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

    // The owner adds a key and a card; a card keeps only its last 4 digits.
    let item = |kind, label: &str, last4: Option<&str>| HeldItemInput {
        id: None,
        place_id: location,
        kind,
        label: label.into(),
        value_cents: Some(2_500),
        serial: None,
        card_last4: last4.map(str::to_string),
    };
    assert!(update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_held_item",
        (item(
            HeldItemKind::Card,
            "Supplies card",
            Some("4111111111111111")
        ),),
    )
    .is_err());
    let key = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_held_item",
        (item(HeldItemKind::Key, "Front door key", None),),
    )
    .unwrap();
    let card = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_held_item",
        (item(HeldItemKind::Card, "Supplies card", Some("4821")),),
    )
    .unwrap();
    // Someone with no access is turned away before the canister runs it.
    assert!(pic
        .update_call(
            id,
            stranger,
            "give_held_item",
            encode_args((key, person)).unwrap()
        )
        .is_err());
    let h_key = update::<ApiResult<u64>>(&pic, id, owner, "give_held_item", (key, person)).unwrap();
    let h_card =
        update::<ApiResult<u64>>(&pic, id, owner, "give_held_item", (card, person)).unwrap();

    // Staff can't hand items out, list a place, or close a holding.
    assert!(update::<ApiResult<u64>>(
        &pic,
        id,
        riley,
        "save_held_item",
        (item(HeldItemKind::Key, "Back door key", None),),
    )
    .is_err());
    assert!(query::<ApiResult<Vec<HeldItemView>>>(
        &pic,
        id,
        riley,
        "held_items",
        (location, false)
    )
    .is_err());
    assert!(update::<ApiResult<()>>(
        &pic,
        id,
        riley,
        "close_holding",
        (h_key, HandBack::Returned, None::<String>),
    )
    .is_err());
    // Riley sees their own items and says they have the key.
    let mine = query::<ApiResult<Vec<HoldingView>>>(&pic, id, riley, "my_holdings", ()).unwrap();
    assert_eq!(mine.len(), 2);
    assert!(mine.iter().any(|h| h.card_last4.as_deref() == Some("4821")));
    update::<ApiResult<()>>(&pic, id, riley, "confirm_holding", (h_key,)).unwrap();
    let theirs =
        query::<ApiResult<Vec<HoldingView>>>(&pic, id, owner, "person_holdings", (person,))
            .unwrap();
    assert!(theirs
        .iter()
        .find(|h| h.id == h_key)
        .unwrap()
        .confirmed_at_ns
        .is_some());
    let place =
        query::<ApiResult<Vec<HeldItemView>>>(&pic, id, owner, "held_items", (location, false))
            .unwrap();
    assert_eq!(place.len(), 2);
    assert!(place.iter().all(|i| i.holding.is_some()));

    // A last day makes one hand-back row per item, waiting on the manager.
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "record_last_day",
        (LastDayRequest {
            person_id: person,
            last_day: today.clone(),
            reason: "Moving away".into(),
            leave_type: None,
        },),
    )
    .unwrap();
    let rows = |pic: &pocket_ic::PocketIc| {
        query::<ApiResult<Vec<JoinLeaveView>>>(pic, id, owner, "joining_leaving", (None::<u64>,))
            .unwrap()
            .into_iter()
            .find(|p| p.leaving)
            .unwrap()
            .steps
            .into_iter()
            .filter(|s| s.key == "hand_back")
            .collect::<Vec<_>>()
    };
    let r = rows(&pic);
    assert_eq!(r.len(), 2);
    assert!(r
        .iter()
        .all(|s| s.waits_on == WaitsOn::Manager && s.due_date.as_deref() == Some(today.as_str())));

    // Closing them: the key comes back, the card is written off with a note.
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "close_holding",
        (h_key, HandBack::Returned, None::<String>),
    )
    .unwrap();
    assert!(update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "close_holding",
        (h_card, HandBack::WriteOff, None::<String>),
    )
    .is_err());
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "close_holding",
        (h_card, HandBack::WriteOff, Some("Lost".to_string())),
    )
    .unwrap();
    let r = rows(&pic);
    assert_eq!(
        r.iter()
            .filter_map(|s| s.outcome.as_deref())
            .collect::<Vec<_>>(),
        vec!["returned", "written_off"]
    );
    let place =
        query::<ApiResult<Vec<HeldItemView>>>(&pic, id, owner, "held_items", (location, false))
            .unwrap();
    assert_eq!(place.len(), 1, "the written-off card leaves the list");
    assert!(place[0].holding.is_none());
}
