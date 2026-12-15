//! Salary, date of birth and home address end to end with vetKeys (#78), using
//! PocketIC's vetKD test keys and the Rust client library in place of the browser.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::people_api::*;
use organization::search_api::*;
use organization::sensitive_api::*;

use candid::Principal;
use ic_vetkeys::{
    DerivedPublicKey, EncryptedVetKey, IbeCiphertext, IbeIdentity, IbeSeed, TransportSecretKey,
};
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

fn open(
    pic: &pocket_ic::PocketIc,
    id: Principal,
    who: Principal,
    target: SensitiveKeyFor,
    dpk: &DerivedPublicKey,
    ct: &[u8],
) -> Vec<u8> {
    let tsk = TransportSecretKey::from_seed(vec![7; 32]).unwrap();
    let k = update::<ApiResult<SensitiveKey>>(
        pic,
        id,
        who,
        "sensitive_key",
        (target, tsk.public_key()),
    )
    .unwrap();
    let vetkey = EncryptedVetKey::deserialize(&k.encrypted_key)
        .unwrap()
        .decrypt_and_verify(&tsk, dpk, &k.identity)
        .unwrap();
    IbeCiphertext::deserialize(ct)
        .unwrap()
        .decrypt(&vetkey)
        .unwrap()
}

#[test]
fn hr_and_the_person_read_salary_and_a_manager_gets_ciphertext_only() {
    let pic = pocket_ic::PocketIcBuilder::new()
        .with_application_subnet()
        .with_ii_subnet()
        .build();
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
    let north = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_unit",
        (NewUnit {
            legal_entity_id: company,
            kind: NodeKindKey::Location,
            name: "North".into(),
            time_zone: "America/Chicago".into(),
            address: None,
        },),
    )
    .unwrap();
    let (hr, manager, staff) = (user("hr"), user("manager"), user("staff"));
    grant(&pic, id, owner, hr, RoleKey::HrManager, company);
    grant(&pic, id, owner, manager, RoleKey::LocationManager, north);
    grant(&pic, id, owner, staff, RoleKey::Staff, north);
    let ann = update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (PersonInputView {
            id: None,
            display_name: "Ann".into(),
            work_email: None,
            work_phone: None,
            principal: Some(staff.to_text()),
            personal: None,
            first_job: Some(JobInputView {
                id: None,
                person_id: 0,
                company_id: company,
                location_id: Some(north),
                job_title_id: None,
                manager_id: None,
                start_date: "2026-01-05".into(),
                end_date: None,
                pay_type: PayTypeKey::Hourly,
                remote: None,
            }),
        },),
    )
    .unwrap();

    // HR encrypts in the "browser" to the company's HR identity and to Ann's.
    let pk =
        update::<ApiResult<SensitivePublicKey>>(&pic, id, hr, "sensitive_public_key", ()).unwrap();
    let dpk = DerivedPublicKey::deserialize(&pk.public_key).unwrap();
    let fields =
        br#"{"pay_rate_cents":2500,"date_of_birth":"1990-04-02","home_address":"1 Main St"}"#;
    let seal = |identity: String| {
        IbeCiphertext::encrypt(
            &dpk,
            &IbeIdentity::from_bytes(identity.as_bytes()),
            fields,
            &IbeSeed::from_bytes(&[3; 32]).unwrap(),
        )
        .serialize()
    };
    let hr_ct = seal(format!("hr:{company}:v1"));
    let own_ct = seal(format!("person:{ann}"));
    update::<ApiResult<()>>(
        &pic,
        id,
        hr,
        "save_person_sensitive",
        (SaveSensitive {
            person_id: ann,
            company_id: company,
            hr_version: 1,
            hr_ciphertext: hr_ct.clone(),
            self_ciphertext: own_ct,
        },),
    )
    .unwrap();

    // The manager sees ciphertext, and gets no key.
    let seen = update::<ApiResult<Vec<SealedView>>>(&pic, id, manager, "person_sensitive", (ann,))
        .unwrap();
    assert_eq!(seen[0].hr_ciphertext, hr_ct);
    assert!(!seen[0].hr_can_open && seen[0].self_ciphertext.is_none());
    let tsk = TransportSecretKey::from_seed(vec![9; 32]).unwrap();
    let denied = update::<ApiResult<SensitiveKey>>(
        &pic,
        id,
        manager,
        "sensitive_key",
        (
            SensitiveKeyFor::Company {
                company_id: company,
                version: None,
            },
            tsk.public_key(),
        ),
    )
    .unwrap_err();
    assert!(matches!(denied, ApiError::Denied(_)), "{denied:?}");

    // HR opens it, and the view is logged.
    let seen =
        update::<ApiResult<Vec<SealedView>>>(&pic, id, hr, "person_sensitive", (ann,)).unwrap();
    assert_eq!(
        open(
            &pic,
            id,
            hr,
            SensitiveKeyFor::Company {
                company_id: company,
                version: None
            },
            &dpk,
            &seen[0].hr_ciphertext
        ),
        fields
    );
    // Ann opens her own copy with her own key.
    let mine =
        update::<ApiResult<Vec<SealedView>>>(&pic, id, staff, "person_sensitive", (ann,)).unwrap();
    assert_eq!(
        open(
            &pic,
            id,
            staff,
            SensitiveKeyFor::Me,
            &dpk,
            mine[0].self_ciphertext.as_ref().unwrap()
        ),
        fields
    );
    // Ann's key doesn't open HR's copy.
    let tsk = TransportSecretKey::from_seed(vec![5; 32]).unwrap();
    let k = update::<ApiResult<SensitiveKey>>(
        &pic,
        id,
        staff,
        "sensitive_key",
        (SensitiveKeyFor::Me, tsk.public_key()),
    )
    .unwrap();
    let hers = EncryptedVetKey::deserialize(&k.encrypted_key)
        .unwrap()
        .decrypt_and_verify(&tsk, &dpk, &k.identity)
        .unwrap();
    assert!(IbeCiphertext::deserialize(&hr_ct)
        .unwrap()
        .decrypt(&hers)
        .is_err());

    let audit = query::<ApiResult<AuditPageView>>(
        &pic,
        id,
        owner,
        "audit_search",
        (AuditSearch {
            action: Some("people.sensitive_view".into()),
            ..Default::default()
        },),
    )
    .unwrap();
    assert_eq!(
        audit.rows.len(),
        2,
        "HR's and Ann's views; the manager's ciphertext isn't a view"
    );
}
