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
            language: None,
        },),
    )
}

/// #274: an invite can ask for its email in Vietnamese (the text itself is
/// checked in the core tests).
#[test]
fn an_invite_can_be_emailed_in_vietnamese() {
    let o = setup();
    let issued: InviteIssued = update::<ApiResult<InviteIssued>>(
        &o.pic,
        o.id,
        o.owner,
        "create_invite",
        (NewInvite {
            email: Some("lan@example.com".into()),
            role: RoleKey::Staff,
            node_id: o.location,
            mode: AccessMode::Operate,
            grant_valid_to_ns: None,
            needs_approval: false,
            app_origin: ORIGIN.into(),
            language: Some(organization::people_api::LanguageKey::Vietnamese),
        },),
    )
    .unwrap();
    assert!(issued.emailed);
}

fn redeem(o: &Org, who: Principal, code: &str) -> ApiResult<JoinedTeam> {
    update(&o.pic, o.id, who, "redeem_invite", (code,))
}

/// Opens a link with no email; the inviter then lets the person in (#394).
fn join(o: &Org, who: Principal, issued: &InviteIssued, by: Principal) -> JoinedTeam {
    let held = redeem(o, who, issued.code.as_deref().unwrap()).unwrap();
    assert_eq!(held.waiting, Some(true));
    assert!(roles(o, who).is_empty(), "nothing until let in");
    update::<ApiResult<JoinedTeam>>(&o.pic, o.id, by, "let_in_invite", (issued.id,)).unwrap()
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
    join(&o, manager, &issued, o.owner);
    assert_eq!(roles(&o, manager), vec![RoleKey::LocationManager]);
    assert!(matches!(
        invite(&o, manager, RoleKey::Admin, o.location, AccessMode::Operate),
        Err(ApiError::Denied(_))
    ));

    // Staff invite by QR code: redeemed once, the grant starts.
    let staff = invite(&o, manager, RoleKey::Staff, o.location, AccessMode::Operate).unwrap();
    let code = staff.code.clone().unwrap();
    assert_eq!(
        staff.link.as_deref(),
        Some(format!("{ORIGIN}/join#{code}").as_str())
    );
    let newbie = user("newbie");
    let joined = join(&o, newbie, &staff, manager);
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

#[test]
fn a_spreadsheet_of_invites_is_checked_then_sent() {
    use organization::bulk_invites_api::*;
    let o = setup();
    let row = |line: u32, email: &str, role: &str, place: &str| BulkInviteRow {
        line,
        email: email.into(),
        role: role.into(),
        place: place.into(),
        mode: String::new(),
        ends: String::new(),
    };
    let rows = vec![
        row(2, "mia@example.com", "Location manager", "location 1"),
        row(3, "an@example", "Staff", "Location 1"),
        row(4, "tom@example.com", "Admin", "Location 1"),
    ];
    let checked = update::<ApiResult<Vec<BulkInviteResult>>>(
        &o.pic,
        o.id,
        o.owner,
        "check_bulk_invites",
        (rows.clone(), ORIGIN.to_string()),
    )
    .unwrap();
    assert_eq!(checked[0].problem, None);
    assert_eq!(checked[0].node_id, Some(o.location));
    assert_eq!(checked[1].problem.as_deref(), Some("Email looks wrong"));
    assert!(checked[2].problem.is_some());
    let none =
        query::<ApiResult<Vec<InviteView>>>(&o.pic, o.id, o.owner, "list_invites", (o.location,))
            .unwrap();
    assert!(none.is_empty(), "a check keeps nothing");

    let sent = update::<ApiResult<Vec<BulkInviteResult>>>(
        &o.pic,
        o.id,
        o.owner,
        "send_bulk_invites",
        (BulkInviteRequest {
            rows,
            needs_approval: false,
            app_origin: ORIGIN.into(),
        },),
    )
    .unwrap();
    assert!(sent[0].invite_id.is_some());
    assert!(sent[1].invite_id.is_none() && sent[2].invite_id.is_none());
    let list =
        query::<ApiResult<Vec<InviteView>>>(&o.pic, o.id, o.owner, "list_invites", (o.location,))
            .unwrap();
    assert_eq!(list.len(), 1);

    // Someone with no access is turned away before any row is looked at.
    let stranger = o.pic.update_call(
        o.id,
        user("stranger"),
        "check_bulk_invites",
        candid::encode_args((
            vec![row(2, "x@example.com", "Staff", "Location 1")],
            ORIGIN.to_string(),
        ))
        .unwrap(),
    );
    match stranger {
        Err(_) => {}
        Ok(bytes) => {
            let r: ApiResult<Vec<BulkInviteResult>> = candid::decode_one(&bytes).unwrap();
            assert!(r.is_err() || r.unwrap()[0].problem.is_some());
        }
    }
}

/// 0048: an invite never adds a second role; a role changes with change_role.
#[test]
fn one_role_per_person() {
    let o = setup();
    let lm = invite(
        &o,
        o.owner,
        RoleKey::LocationManager,
        o.location,
        AccessMode::Operate,
    )
    .unwrap();
    let manager = user("manager");
    join(&o, manager, &lm, o.owner);

    let staff = invite(&o, o.owner, RoleKey::Staff, o.location, AccessMode::Operate).unwrap();
    let code = staff.code.clone().unwrap();
    let r = redeem(&o, manager, &code);
    assert!(
        matches!(&r, Err(ApiError::Denied(m)) if m.contains("work here as Location manager")),
        "{r:?}"
    );
    let r = redeem(&o, o.owner, &code);
    assert!(
        matches!(&r, Err(ApiError::Denied(m)) if m.contains("own this business")),
        "{r:?}"
    );
    assert_eq!(roles(&o, manager), vec![RoleKey::LocationManager]);

    // The owner changes the role instead: the old one ends as the new starts.
    let grant = query::<ApiResult<Me>>(&o.pic, o.id, manager, "whoami", ())
        .unwrap()
        .grants[0]
        .id;
    update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        o.owner,
        "change_role",
        (ChangeRoleRequest {
            grant_id: grant,
            role: RoleKey::Staff,
            node_id: None,
            mode: AccessMode::Operate,
            custom_role_id: None,
        },),
    )
    .unwrap();
    assert_eq!(roles(&o, manager), vec![RoleKey::Staff]);
    // Someone new still joins with the open invite.
    join(&o, user("newbie"), &staff, o.owner);
}
