//! Staff invitations through the real canister (#71).
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use pocket_ic::PocketIc;

const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";

struct Org {
    pic: PocketIc,
    id: Principal,
    owner: Principal,
    location: u64,
}

fn setup() -> Org {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let root = update::<ApiResult<u64>>(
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
    let _ = root;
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
    let location = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_unit",
        (NewUnit {
            legal_entity_id: company,
            kind: NodeKindKey::Location,
            name: "Location 1".into(),
            time_zone: "America/Chicago".into(),
            address: None,
        },),
    )
    .unwrap();
    Org {
        pic,
        id,
        owner,
        location,
    }
}

fn invite(
    o: &Org,
    by: Principal,
    role: RoleKey,
    node: u64,
    mode: AccessMode,
) -> ApiResult<InviteIssued> {
    update(
        &o.pic,
        o.id,
        by,
        "create_invite",
        (NewInvite {
            email: None,
            role,
            node_id: node,
            mode,
            grant_valid_to_ns: None,
            needs_approval: false,
            app_origin: ORIGIN.into(),
        },),
    )
}

fn redeem(o: &Org, who: Principal, code: &str) -> ApiResult<JoinedTeam> {
    update(&o.pic, o.id, who, "redeem_invite", (code,))
}

fn roles(o: &Org, who: Principal) -> Vec<RoleKey> {
    match query::<ApiResult<Me>>(&o.pic, o.id, who, "whoami", ()) {
        Ok(me) => me.grants.into_iter().map(|g| g.role).collect(),
        Err(_) => vec![],
    }
}

#[test]
fn invites_are_redeemed_once_within_rights_and_expire() {
    let o = setup();

    // A manager at the location may invite staff there, but not an Admin.
    let issued = invite(
        &o,
        o.owner,
        RoleKey::LocationManager,
        o.location,
        AccessMode::Operate,
    )
    .unwrap();
    let manager = user("manager");
    redeem(&o, manager, issued.code.as_deref().unwrap()).unwrap();
    assert_eq!(roles(&o, manager), vec![RoleKey::LocationManager]);
    assert!(matches!(
        invite(&o, manager, RoleKey::Admin, o.location, AccessMode::Operate),
        Err(ApiError::Denied(_))
    ));

    // Staff invite by QR code: redeemed once, the grant starts.
    let staff = invite(&o, manager, RoleKey::Staff, o.location, AccessMode::Operate).unwrap();
    let code = staff.code.unwrap();
    assert_eq!(
        staff.link.as_deref(),
        Some(format!("{ORIGIN}/join#{code}").as_str())
    );
    let newbie = user("newbie");
    let joined = redeem(&o, newbie, &code).unwrap();
    assert_eq!(
        (joined.role, joined.place.as_str()),
        (RoleKey::Staff, "Location 1")
    );
    assert_eq!(roles(&o, newbie), vec![RoleKey::Staff]);
    let again = redeem(&o, user("someone-else"), &code);
    assert!(matches!(again, Err(ApiError::Invalid(m)) if m.contains("already been used")));
    assert!(roles(&o, user("someone-else")).is_empty());

    // The inviter's list shows it used, and survives an upgrade.
    upgrade(&o.pic, test_controller(), o.id, built_wasm("organization"));
    let list =
        query::<ApiResult<Vec<InviteView>>>(&o.pic, o.id, manager, "list_invites", (o.location,))
            .unwrap();
    assert_eq!(list[0].status, InviteStatus::Redeemed);
    assert_eq!(list[0].redeemed_by, Some(newbie));

    // An expired invite: a clear message, nothing granted.
    let late = invite(&o, manager, RoleKey::Staff, o.location, AccessMode::Operate).unwrap();
    o.pic
        .advance_time(std::time::Duration::from_secs(7 * 24 * 3600 + 60));
    o.pic.tick();
    let r = redeem(&o, user("late"), late.code.as_deref().unwrap());
    assert!(matches!(r, Err(ApiError::Invalid(m)) if m.contains("expired")));
    assert!(roles(&o, user("late")).is_empty());
}
