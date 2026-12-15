use super::*;
use crate::access::{Mode as GrantMode, Role};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, HR, MANAGER, OWNER, STAFF};
use crate::people::{self, JobInput, PersonInput};
use crate::time::{self, ClockOut, Tag};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::SigningKey;

const ANN: &str = "aaaaa-aaaaa";
const BAO: &str = "bbbbb-bbbbb";
const HOUR: u64 = 3_600 * 1_000_000_000;
const NOW: u64 = 1_797_000_000_000_000_000;
const ORIGIN: &str = "https://abcde-aaaaa-aaaaa-aaaaa-cai.icp0.io";
const RP: &str = "abcde-aaaaa-aaaaa-aaaaa-cai.icp0.io";

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

fn origins() -> Vec<String> {
    vec![ORIGIN.to_string()]
}

/// Ann and Bao are staff at Location 1.
fn setup() -> (Sample, i64, i64) {
    let s = sample();
    for p in [ANN, BAO] {
        give(
            &s.conn,
            MANAGER,
            p,
            Role::Staff,
            s.location_1,
            GrantMode::Operate,
        );
    }
    let add = |name: &str, principal: &str| {
        people::save_person(
            &s.conn,
            &at(HR, NOW),
            &PersonInput {
                id: None,
                display_name: name.into(),
                work_email: None,
                work_phone: None,
                principal: Some(principal.into()),
                personal: None,
            },
            Some(&JobInput {
                id: None,
                person_id: 0,
                company_id: s.company_a,
                location_id: Some(s.location_1),
                job_title_id: None,
                manager_id: None,
                start_date: "2026-01-05".into(),
                end_date: None,
                pay_type: PayType::Hourly,
                remote: None,
            }),
        )
        .unwrap()
    };
    let ann = add("Ann", ANN);
    let bao = add("Bao", BAO);
    (s, ann, bao)
}

fn job(s: &Sample, who: &str, now: u64) -> i64 {
    time::my_time(&s.conn, &at(who, now), now - HOUR, now + HOUR)
        .unwrap()
        .places[0]
        .job_id
}

fn b64url(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn auth(rp: &str, flags: u8, count: u32) -> Vec<u8> {
    let mut a = Sha256::digest(rp.as_bytes()).to_vec();
    a.push(flags);
    a.extend_from_slice(&count.to_be_bytes());
    a
}

fn client(kind: &str, challenge: &[u8], origin: &str) -> Vec<u8> {
    format!(
        r#"{{"type":"{kind}","challenge":"{}","origin":"{origin}","crossOrigin":false}}"#,
        b64url(challenge)
    )
    .into_bytes()
}

struct Phone {
    key: SigningKey,
    id: Vec<u8>,
    count: u32,
}

impl Phone {
    fn new(seed: u8) -> Self {
        let mut bytes = [7u8; 32];
        bytes[0] = seed;
        Phone {
            key: SigningKey::from_bytes(&bytes.into()).unwrap(),
            id: vec![seed; 16],
            count: 0,
        }
    }
    fn spki(&self) -> Vec<u8> {
        let mut v = vec![
            0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06,
            0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
        ];
        v.extend_from_slice(self.key.verifying_key().to_sec1_point(false).as_bytes());
        v
    }
    fn register(&self, s: &Sample, who: &str, person: i64, now: u64) -> CoreResult<()> {
        let c = new_challenge(&s.conn, &at(who, now), person, true, [9; 32]).unwrap();
        register(
            &s.conn,
            &at(who, now),
            person,
            &NewPasskey {
                credential_id: self.id.clone(),
                public_key_spki: self.spki(),
                authenticator_data: auth(RP, 0x45, 0),
                client_data_json: client("webauthn.create", &c, ORIGIN),
            },
            &origins(),
        )
    }
    fn sign(&mut self, challenge: &[u8], flags: u8) -> Assertion {
        self.count += 1;
        let authenticator_data = auth(RP, flags, self.count);
        let client_data_json = client("webauthn.get", challenge, ORIGIN);
        let mut msg = authenticator_data.clone();
        msg.extend_from_slice(&Sha256::digest(&client_data_json));
        let sig: Signature = self.key.sign(&msg);
        Assertion {
            credential_id: self.id.clone(),
            authenticator_data,
            client_data_json,
            signature: sig.to_der().as_bytes().to_vec(),
        }
    }
}

/// Clocks `who` in at `now` with `proof`, then out an hour later; returns the entry.
fn shift(s: &Sample, who: &str, now: u64, proof: Option<&Proof>) -> time::Entry {
    let id = time::clock_in_checked(
        &s.conn,
        &at(who, now),
        job(s, who, now),
        None,
        proof,
        &origins(),
    )
    .unwrap();
    time::clock_out(
        &s.conn,
        &at(who, now + HOUR),
        &ClockOut {
            tag: Tag {
                client_id: None,
                project: None,
            },
            cash_tips_cents: 0,
            note: None,
            device_time_ns: None,
        },
    )
    .unwrap();
    time::my_time(&s.conn, &at(who, now + HOUR), now - HOUR, now + 2 * HOUR)
        .unwrap()
        .recent
        .into_iter()
        .find(|e| e.id == id)
        .unwrap()
}

fn challenge(s: &Sample, who: &str, person: i64, now: u64, seed: u8) -> Vec<u8> {
    new_challenge(&s.conn, &at(who, now), person, false, [seed; 32]).unwrap()
}

#[test]
fn a_place_that_doesnt_check_changes_nothing() {
    let (s, _, _) = setup();
    let e = shift(&s, ANN, NOW, None);
    assert_eq!(
        (e.check, e.check_reason, e.has_photo),
        (Kind::None, None, false)
    );
}

#[test]
fn only_the_owner_or_an_admin_turns_it_on_and_places_below_follow() {
    let (s, _, _) = setup();
    assert!(set_mode(&s.conn, &at(STAFF, NOW), s.location_1, Mode::Passkey).is_err());
    assert!(set_mode(&s.conn, &at(MANAGER, NOW), s.location_1, Mode::Passkey).is_err());
    set_mode(&s.conn, &at(OWNER, NOW), s.company_a, Mode::Photo).unwrap();
    assert_eq!(mode_at(&s.conn, s.location_1).unwrap(), Mode::Photo);
    set_mode(&s.conn, &at(OWNER, NOW), s.location_1, Mode::Passkey).unwrap();
    assert_eq!(mode_at(&s.conn, s.location_1).unwrap(), Mode::Passkey);
    set_mode(&s.conn, &at(OWNER, NOW), s.location_1, Mode::Off).unwrap();
    assert_eq!(mode_at(&s.conn, s.location_1).unwrap(), Mode::Photo);
    let audited: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM audit_event WHERE action = 'time.clock_check'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audited, 3);
}

#[test]
fn face_id_checks_the_clock_in_once_and_only_for_its_owner() {
    let (s, ann, bao) = setup();
    set_mode(&s.conn, &at(OWNER, NOW), s.location_1, Mode::Passkey).unwrap();
    let mut phone = Phone::new(1);
    phone.register(&s, ANN, ann, NOW).unwrap();
    assert_eq!(passkeys_of(&s.conn, ann).unwrap(), vec![phone.id.clone()]);

    // A good answer: checked, and not a new phone (it's the first).
    let c = challenge(&s, ANN, ann, NOW, 1);
    let a = phone.sign(&c, 0x05);
    let e = shift(&s, ANN, NOW, Some(&Proof::Passkey(a.clone())));
    assert_eq!((e.check, e.check_new_device), (Kind::Passkey, false));

    // The same answer again: the challenge is gone.
    let e = shift(&s, ANN, NOW + 2 * HOUR, Some(&Proof::Passkey(a)));
    assert_eq!(e.check, Kind::Unchecked);
    assert!(e.check_reason.unwrap().contains("already used"));

    // Bao can't use Ann's phone key, even with a fresh challenge of his.
    let c = challenge(&s, BAO, bao, NOW + 4 * HOUR, 2);
    let e = shift(
        &s,
        BAO,
        NOW + 4 * HOUR,
        Some(&Proof::Passkey(phone.sign(&c, 0x05))),
    );
    assert!(e.check_reason.unwrap().contains("someone else"));
}

#[test]
fn a_bad_signature_a_late_answer_or_no_face_check_is_flagged_not_blocked() {
    let (s, ann, _) = setup();
    set_mode(&s.conn, &at(OWNER, NOW), s.location_1, Mode::Passkey).unwrap();
    let mut phone = Phone::new(1);
    phone.register(&s, ANN, ann, NOW).unwrap();

    let c = challenge(&s, ANN, ann, NOW, 1);
    let mut a = phone.sign(&c, 0x05);
    a.authenticator_data[36] ^= 1;
    let e = shift(&s, ANN, NOW, Some(&Proof::Passkey(a)));
    assert!(
        e.check_reason.unwrap().contains("signature"),
        "tampered data"
    );

    let c = challenge(&s, ANN, ann, NOW + 2 * HOUR, 2);
    let e = shift(
        &s,
        ANN,
        NOW + 2 * HOUR,
        Some(&Proof::Passkey(phone.sign(&c, 0x01))),
    );
    assert!(
        e.check_reason.unwrap().contains("face, finger"),
        "no user verification"
    );

    let c = challenge(&s, ANN, ann, NOW + 4 * HOUR, 3);
    let late = NOW + 4 * HOUR + CHALLENGE_TTL_NS + 1;
    let e = shift(&s, ANN, late, Some(&Proof::Passkey(phone.sign(&c, 0x05))));
    assert!(e.check_reason.unwrap().contains("5 minutes"));

    let e = shift(
        &s,
        ANN,
        NOW + 7 * HOUR,
        Some(&Proof::Skipped("no screen lock".into())),
    );
    assert_eq!(e.check_reason.as_deref(), Some("no screen lock"));
    let e = shift(&s, ANN, NOW + 9 * HOUR, None);
    assert_eq!(
        e.check_reason.as_deref(),
        Some("an older version of the app")
    );
}

#[test]
fn a_second_phone_is_flagged_on_its_first_clock_in() {
    let (s, ann, _) = setup();
    set_mode(&s.conn, &at(OWNER, NOW), s.location_1, Mode::Passkey).unwrap();
    Phone::new(1).register(&s, ANN, ann, NOW).unwrap();
    let mut second = Phone::new(2);
    second.register(&s, ANN, ann, NOW).unwrap();
    let c = challenge(&s, ANN, ann, NOW, 1);
    let e = shift(&s, ANN, NOW, Some(&Proof::Passkey(second.sign(&c, 0x05))));
    assert_eq!((e.check, e.check_new_device), (Kind::Passkey, true));
    let c = challenge(&s, ANN, ann, NOW + 2 * HOUR, 2);
    let e = shift(
        &s,
        ANN,
        NOW + 2 * HOUR,
        Some(&Proof::Passkey(second.sign(&c, 0x05))),
    );
    assert_eq!((e.check, e.check_new_device), (Kind::Passkey, false));
}

#[test]
fn setting_up_needs_this_installs_address_and_a_face_check() {
    let (s, ann, _) = setup();
    let phone = Phone::new(1);
    let try_with = |origin: &str, flags: u8, spki: Vec<u8>| {
        let c = new_challenge(&s.conn, &at(ANN, NOW), ann, true, [flags; 32]).unwrap();
        register(
            &s.conn,
            &at(ANN, NOW),
            ann,
            &NewPasskey {
                credential_id: phone.id.clone(),
                public_key_spki: spki,
                authenticator_data: auth(RP, flags, 0),
                client_data_json: client("webauthn.create", &c, origin),
            },
            &origins(),
        )
    };
    assert!(try_with("https://evil.example", 0x45, phone.spki()).is_err());
    assert!(try_with(ORIGIN, 0x41, phone.spki()).is_err());
    assert!(try_with(ORIGIN, 0x45, vec![0; 91]).is_err());
    assert!(passkeys_of(&s.conn, ann).unwrap().is_empty());
    try_with(ORIGIN, 0x45, phone.spki()).unwrap();
    assert_eq!(passkeys_of(&s.conn, ann).unwrap().len(), 1);
}

#[test]
fn photos_are_for_managers_hr_the_owner_and_the_person_then_deleted() {
    let (s, _, _) = setup();
    set_mode(&s.conn, &at(OWNER, NOW), s.location_1, Mode::Photo).unwrap();
    let jpeg = [&[0xFF, 0xD8, 0xFF, 0xE0][..], &[1u8; 200]].concat();
    let e = shift(&s, ANN, NOW, Some(&Proof::Photo(jpeg.clone())));
    assert_eq!((e.check, e.has_photo), (Kind::Photo, true));
    for who in [ANN, MANAGER, OWNER] {
        assert_eq!(
            photo(&s.conn, &at(who, NOW + HOUR), e.id).unwrap(),
            jpeg,
            "{who}"
        );
    }
    assert!(
        photo(&s.conn, &at(BAO, NOW + HOUR), e.id).is_err(),
        "other staff"
    );
    let views: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM audit_event WHERE action = 'time.photo_view'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(views, 3);

    let not_a_picture = shift(&s, ANN, NOW + 2 * HOUR, Some(&Proof::Photo(vec![1; 100])));
    assert_eq!(not_a_picture.check, Kind::Unchecked);

    assert_eq!(sweep(&s.conn, NOW + PHOTO_KEEP_NS - HOUR).unwrap(), 0);
    assert_eq!(sweep(&s.conn, NOW + PHOTO_KEEP_NS).unwrap(), 1);
    assert!(photo(&s.conn, &at(OWNER, NOW + PHOTO_KEEP_NS), e.id).is_err());
}

#[test]
fn an_offline_clock_in_is_marked_offline() {
    let (s, _, _) = setup();
    set_mode(&s.conn, &at(OWNER, NOW), s.location_1, Mode::Photo).unwrap();
    let jpeg = [&[0xFF, 0xD8, 0xFF, 0xE0][..], &[1u8; 200]].concat();
    let id = time::clock_in_checked(
        &s.conn,
        &at(ANN, NOW),
        job(&s, ANN, NOW),
        Some(NOW - HOUR),
        Some(&Proof::Photo(jpeg)),
        &origins(),
    )
    .unwrap();
    let open = time::my_time(&s.conn, &at(ANN, NOW), NOW - 2 * HOUR, NOW + HOUR)
        .unwrap()
        .open
        .unwrap();
    assert_eq!(
        (open.id, open.check, open.check_reason.as_deref()),
        (id, Kind::Unchecked, Some("offline"))
    );
}

#[test]
fn base64url_reads_what_browsers_send() {
    assert_eq!(base64url("AQID").unwrap(), vec![1, 2, 3]);
    assert_eq!(base64url(&b64url(&[9; 32])).unwrap(), vec![9; 32]);
    assert!(base64url("a+b/").is_none());
}

#[test]
fn face_id_works_only_at_this_installs_addresses() {
    let app = vec!["https://abc.icp0.io".to_string()];
    assert_eq!(
        rp_for("https://abc.icp0.io", &app).as_deref(),
        Some("abc.icp0.io")
    );
    assert_eq!(rp_for("https://evil.example", &app), None);
    // A live install refuses localhost unless the test address is listed.
    assert_eq!(rp_for("http://localhost:4173", &app), None);
    let test = vec![app[0].clone(), "http://localhost:4173".to_string()];
    assert_eq!(
        rp_for("http://localhost:4173", &test).as_deref(),
        Some("localhost")
    );
    assert_eq!(rp_for("http://localhost:5173", &test), None);
    // A local replica with no app address allows localhost.
    assert_eq!(
        rp_for("http://localhost:5173", &[]).as_deref(),
        Some("localhost")
    );
}

#[test]
fn face_id_keys_go_when_the_last_job_ends() {
    let (s, ann, bao) = setup();
    Phone::new(1).register(&s, ANN, ann, NOW).unwrap();
    Phone::new(2).register(&s, BAO, bao, NOW).unwrap();
    s.conn
        .execute(
            "UPDATE job SET end_date = '2026-01-06' WHERE person_id = ?1",
            [ann],
        )
        .unwrap();
    sweep(&s.conn, NOW).unwrap();
    assert!(passkeys_of(&s.conn, ann).unwrap().is_empty());
    assert_eq!(passkeys_of(&s.conn, bao).unwrap().len(), 1);
}
