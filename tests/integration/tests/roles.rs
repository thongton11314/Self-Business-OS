//! Admin-adjustable roles through the canister (#242): a custom role is granted
//! like a built-in one, and a change reaches the guard on the holder's next call.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;

use integration_tests::{call_query as query, call_update as update};

#[test]
fn a_custom_role_is_granted_and_a_change_reaches_the_next_call() {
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

    let lead = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_custom_role",
        (CreateCustomRoleRequest {
            name: "People lead".into(),
            base: RoleKey::HrManager,
        },),
    )
    .unwrap();
    let holder = user("people-lead");
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (GrantRequest {
            principal: holder,
            role: RoleKey::HrManager,
            node_id: root,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
            custom_role_id: Some(lead),
        },),
    )
    .unwrap();
    let me: Me = query::<ApiResult<Me>>(&pic, id, holder, "whoami", ()).unwrap();
    assert_eq!(me.grants[0].custom_role_id, Some(lead));

    // HR managers see access, so the holder can open the Roles screen.
    let page: RolesPage =
        query::<ApiResult<RolesPage>>(&pic, id, holder, "list_roles", ()).unwrap();
    assert_eq!(page.roles.len(), 9);
    assert_eq!(page.permissions.len(), page.roles[0].defaults.len());
    let mine = page
        .roles
        .iter()
        .find(|r| r.role == RoleRefArg::Custom(lead))
        .unwrap();
    assert_eq!(mine.people, 1);

    // Nobody but the owner changes an owner-only permission.
    let off = SetRolePermissionRequest {
        role: RoleRefArg::Custom(lead),
        permission: "access.read".into(),
        allowed: false,
    };
    assert!(update::<ApiResult<RoleChangeView>>(
        &pic,
        id,
        holder,
        "set_role_permission",
        (off.clone(),)
    )
    .is_err());
    // Taking it away applies at once: the holder's next call is refused.
    update::<ApiResult<RoleChangeView>>(&pic, id, owner, "set_role_permission", (off,)).unwrap();
    assert!(query::<ApiResult<RolesPage>>(&pic, id, holder, "list_roles", ()).is_err());

    // Reset brings it back. Giving back an owner-only permission waits 24 hours,
    // like any owner-only grant, and the role can't be deleted while it's held.
    let n = update::<ApiResult<u32>>(&pic, id, owner, "reset_role", (RoleRefArg::Custom(lead),))
        .unwrap();
    assert_eq!(n, 1);
    assert!(query::<ApiResult<RolesPage>>(&pic, id, holder, "list_roles", ()).is_err());
    pic.advance_time(std::time::Duration::from_secs(24 * 3600 + 1));
    pic.tick();
    assert!(query::<ApiResult<RolesPage>>(&pic, id, holder, "list_roles", ()).is_ok());
    assert!(update::<ApiResult<()>>(&pic, id, owner, "delete_custom_role", (lead,)).is_err());
}
