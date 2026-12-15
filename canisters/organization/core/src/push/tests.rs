use super::*;
use crate::access::{Mode as GrantMode, Role};
use crate::fixture::{give, sample, Sample, MANAGER};
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::VerifyingKey;

const ANN: &str = "aaaaa-aaaaa";
const BOB: &str = "2vxsx-fae-not-a-member";
const NOW: u64 = 1_800_000_000 * NS_PER_SEC;

fn at(actor: &str) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns: NOW,
    }
}

fn d(s: &str) -> Vec<u8> {
    b64url_decode(&s.replace([' ', '\n'], "")).unwrap()
}

// RFC 8291 Appendix A.
const UA_PUBLIC: &str =
    "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";

/// Ann is staff at Location 1.
fn setup() -> Sample {
    let s = sample();
    give(
        &s.conn,
        MANAGER,
        ANN,
        Role::Staff,
        s.location_1,
        GrantMode::Operate,
    );
    s
}

fn phone(endpoint: &str) -> Subscribe {
    Subscribe {
        endpoint: endpoint.into(),
        p256dh: UA_PUBLIC.into(),
        auth: AUTH.into(),
        label: "iPhone".into(),
    }
}

#[test]
fn encryption_matches_the_rfc_8291_example() {
    let ua: [u8; 65] = d(UA_PUBLIC).try_into().unwrap();
    let auth: [u8; 16] = d(AUTH).try_into().unwrap();
    let eph = SecretKey::from_slice(&d("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw")).unwrap();
    let salt: [u8; 16] = d("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap();
    let body = encrypt(
        &ua,
        &auth,
        &eph,
        &salt,
        &d("V2hlbiBJIGdyb3cgdXAsIEkgd2FudCB0byBiZSBhIHdhdGVybWVsb24"),
    )
    .unwrap();
    let mut expected = d(
        "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27ml
         mlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8",
    );
    assert_eq!(expected.len(), 86);
    expected.extend(d(
        "8pfeW0KbunFT06SuDKoJH9Ql87S1QUrdirN6GcG7sFz1y1sqLgVi1VhjVkHsUoEs
         bI_0LpXMuGvnzQ",
    ));
    assert_eq!(b64url(&body), b64url(&expected));
}

#[test]
fn base64url_round_trips() {
    for n in 0..40 {
        let data: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
        assert_eq!(b64url_decode(&b64url(&data)).unwrap(), data);
    }
    assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
    assert!(b64url_decode("a+b").is_none());
}

#[test]
fn the_vapid_token_verifies_with_the_public_key() {
    let key = secret_from(b"vapid", &[7; 32]);
    let jwt = vapid_jwt(
        &key,
        "https://fcm.googleapis.com",
        NOW,
        "https://example.icp0.io",
    );
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    let claims: serde_json::Value = serde_json::from_slice(&d(parts[1])).unwrap();
    assert_eq!(claims["aud"], "https://fcm.googleapis.com");
    assert_eq!(claims["sub"], "https://example.icp0.io");
    assert_eq!(claims["exp"], NOW / NS_PER_SEC + 12 * 3600);
    let sig = Signature::from_slice(&d(parts[2])).unwrap();
    VerifyingKey::from(&key.public_key())
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
        .unwrap();
}

#[test]
fn only_known_push_services_are_accepted() {
    for ok in [
        "https://fcm.googleapis.com/fcm/send/abc",
        "https://updates.push.services.mozilla.com/wpush/v2/abc",
        "https://web.push.apple.com/QGx",
        "https://api.push.apple.com/3/x",
        "https://wns2-by3p.notify.windows.com/w/?token=x",
    ] {
        assert!(service_host(ok).is_ok(), "{ok}");
    }
    for bad in [
        "http://fcm.googleapis.com/fcm/send/abc",
        "https://evil.example/fcm.googleapis.com",
        "https://fcm.googleapis.com.evil.example/x",
        "https://fcm.googleapis.com:8443/x",
        "https://user@fcm.googleapis.com/x",
        "https://notify.windows.com/x",
        "https://fcm.googleapis.com",
        "https://fcm.googleapis.com/a b",
    ] {
        assert!(service_host(bad).is_err(), "{bad}");
    }
}

#[test]
fn people_outside_the_organization_cannot_subscribe() {
    let s = setup();
    let e = subscribe(
        &s.conn,
        &at(BOB),
        &phone("https://fcm.googleapis.com/fcm/send/1"),
    )
    .unwrap_err();
    assert!(matches!(e, CoreError::Denied(_)));
    assert!(matches!(
        public_key(&s.conn, &at(crate::access::ANONYMOUS)),
        Err(CoreError::Denied(_))
    ));
}

#[test]
fn bad_keys_are_refused() {
    let s = setup();
    let mut p = phone("https://fcm.googleapis.com/fcm/send/1");
    p.p256dh = b64url(&[4; 65]);
    assert!(matches!(
        subscribe(&s.conn, &at(ANN), &p),
        Err(CoreError::Invalid(_))
    ));
    let mut p = phone("https://fcm.googleapis.com/fcm/send/1");
    p.auth = b64url(&[1; 15]);
    assert!(matches!(
        subscribe(&s.conn, &at(ANN), &p),
        Err(CoreError::Invalid(_))
    ));
}

#[test]
fn the_key_is_made_once() {
    let s = setup();
    assert_eq!(public_key(&s.conn, &at(ANN)).unwrap(), None);
    let k = ensure_key(&s.conn, &at(ANN), &[1; 32]).unwrap();
    assert_eq!(d(&k).len(), 65);
    assert_eq!(ensure_key(&s.conn, &at(ANN), &[2; 32]).unwrap(), k);
    assert_eq!(public_key(&s.conn, &at(ANN)).unwrap(), Some(k));
}

#[test]
fn a_person_keeps_five_phones_and_only_sees_their_own() {
    let s = setup();
    for i in 0..7 {
        let mut c = at(ANN);
        c.now_ns += i;
        subscribe(
            &s.conn,
            &c,
            &phone(&format!("https://fcm.googleapis.com/fcm/send/{i}")),
        )
        .unwrap();
    }
    let mine = devices(&s.conn, &at(ANN)).unwrap();
    assert_eq!(mine.len(), MAX_DEVICES);
    assert_eq!(mine[0].service, "fcm.googleapis.com");
    assert_eq!(mine[0].label, "iPhone");
    // The same address again updates it, not a sixth.
    subscribe(
        &s.conn,
        &at(ANN),
        &phone("https://fcm.googleapis.com/fcm/send/6"),
    )
    .unwrap();
    assert_eq!(devices(&s.conn, &at(ANN)).unwrap().len(), MAX_DEVICES);
    // A manager can't see or remove Ann's phones.
    assert!(devices(&s.conn, &at(MANAGER)).unwrap().is_empty());
    assert!(!remove_device(&s.conn, &at(MANAGER), mine[0].id).unwrap());
    assert!(!unsubscribe(
        &s.conn,
        &at(MANAGER),
        "https://fcm.googleapis.com/fcm/send/6"
    )
    .unwrap());
    assert!(unsubscribe(&s.conn, &at(ANN), "https://fcm.googleapis.com/fcm/send/6").unwrap());
    assert!(remove_device(&s.conn, &at(ANN), mine[1].id).unwrap());
    assert_eq!(devices(&s.conn, &at(ANN)).unwrap().len(), MAX_DEVICES - 2);
}

#[test]
fn notifications_are_sent_retried_and_dropped() {
    let s = setup();
    let c = &s.conn;
    ensure_key(c, &at(ANN), &[1; 32]).unwrap();
    subscribe(c, &at(ANN), &phone("https://fcm.googleapis.com/fcm/send/a")).unwrap();
    subscribe(c, &at(ANN), &phone("https://web.push.apple.com/b")).unwrap();
    assert_eq!(notify(c, NOW, MANAGER, "x", "y", "/").unwrap(), 0);
    assert_eq!(
        notify(
            c,
            NOW,
            ANN,
            "Your shift starts at 9:00",
            "Open Business OS to clock in.",
            "https://evil.example"
        )
        .unwrap(),
        2
    );
    assert_eq!(next_due_ns(c).unwrap(), Some(NOW));
    let due_now = due(c, NOW, 10).unwrap();
    assert_eq!(due_now.len(), 2);
    let payload: serde_json::Value = serde_json::from_str(&due_now[0].payload).unwrap();
    assert_eq!(payload["url"], "/");
    assert_eq!(payload["title"], "Your shift starts at 9:00");

    // The request is built and encrypted for the phone.
    let p = prepare(c, &due_now[0], NOW, &[9; 32], "https://example.icp0.io").unwrap();
    assert_eq!(p.url, due_now[0].endpoint);
    assert!(p
        .headers
        .iter()
        .any(|(k, v)| k == "authorization" && v.starts_with("vapid t=")));
    assert_eq!(&p.body[16..21], &[0, 0, 16, 0, 65]);

    // Sent.
    record(c, due_now[0].id, Some(201), NOW).unwrap();
    // Busy: retried a minute later, then dropped after the last try.
    let id = due_now[1].id;
    record(c, id, Some(503), NOW).unwrap();
    assert!(due(c, NOW, 10).unwrap().is_empty());
    assert_eq!(next_due_ns(c).unwrap(), Some(NOW + 60 * NS_PER_SEC));
    record(c, id, None, NOW).unwrap();
    record(c, id, Some(429), NOW).unwrap();
    assert!(next_due_ns(c).unwrap().is_some());
    record(c, id, Some(500), NOW).unwrap();
    assert_eq!(next_due_ns(c).unwrap(), None);
    let phones = devices(c, &at(ANN)).unwrap();
    assert_eq!(
        phones.iter().filter(|p| p.last_ok_ns == Some(NOW)).count(),
        1
    );

    // Gone: the phone's subscription is removed.
    notify(c, NOW, ANN, "t", "b", "/").unwrap();
    for n in due(c, NOW, 10).unwrap() {
        record(c, n.id, Some(410), NOW).unwrap();
    }
    assert!(devices(c, &at(ANN)).unwrap().is_empty());
}

#[test]
fn stale_and_piled_up_notifications_are_dropped() {
    let s = setup();
    let c = &s.conn;
    subscribe(c, &at(ANN), &phone("https://fcm.googleapis.com/fcm/send/a")).unwrap();
    for _ in 0..MAX_WAITING + 5 {
        notify(c, NOW, ANN, "t", "b", "/").unwrap();
    }
    let n: i64 = c
        .query_row("SELECT count(*) FROM push_outbox", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, MAX_WAITING);
    assert!(due(c, NOW + (TTL_SECS + 1) * NS_PER_SEC, 50)
        .unwrap()
        .is_empty());
    assert_eq!(next_due_ns(c).unwrap(), None);
}

#[test]
fn long_text_is_clipped() {
    let s = setup();
    let c = &s.conn;
    subscribe(c, &at(ANN), &phone("https://fcm.googleapis.com/fcm/send/a")).unwrap();
    notify(c, NOW, ANN, &"t".repeat(500), &"b".repeat(5000), "/today").unwrap();
    let n = &due(c, NOW, 1).unwrap()[0];
    let v: serde_json::Value = serde_json::from_str(&n.payload).unwrap();
    assert_eq!(v["title"].as_str().unwrap().chars().count(), MAX_TITLE);
    assert_eq!(v["body"].as_str().unwrap().chars().count(), MAX_BODY);
    assert_eq!(v["url"], "/today");
}
