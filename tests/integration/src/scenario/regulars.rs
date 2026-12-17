//! Version 10 (#676, decision 0092): made-up customers on the salons' and
//! bakeries' sales files, so the loyalty screens fill: weekly regulars, people
//! who come every two weeks, monthly and every two months, one-time walk-ins, and
//! regulars who stop coming so the at-risk list has names.
//!
//! Contacts are reserved for fiction: emails at example.com and phones in
//! 555-0100 to 555-0199. A few families share a phone (two first names on one
//! number are two people). Who visits on a day comes from a generator of its
//! own, seeded by the place and the date, so the sales themselves (and every
//! pinned count and balance that comes from them) don't change.

use super::{add_days, Rng};
use organization::money_in::PosFileRow;

const FIRST: &[&str] = &[
    "Ana", "Bao", "Cam", "Dee", "Eli", "Fay", "Gus", "Hana", "Ivy", "Jae", "Kai", "Lena", "Mia",
    "Noor", "Omar", "Pia", "Quinn", "Rae", "Sol", "Tess", "Uma", "Vic", "Wren", "Xena", "Yuki",
    "Zane", "Abe", "Bea", "Cy", "Dora", "Emil", "Fern", "Gia", "Hal", "Iris", "Jude", "Kit", "Lou",
    "Max", "Nell",
];
const LAST: &[&str] = &[
    "Abbot",
    "Brill",
    "Calder",
    "Dunmore",
    "Ellery",
    "Fairley",
    "Gant",
    "Hollis",
    "Ingram",
    "Jessop",
    "Kittredge",
    "Lowell",
    "Marchetti",
    "Nakamura",
    "Okonjo",
    "Pruitt",
    "Quill",
    "Renwick",
    "Stroud",
    "Thackery",
    "Underhill",
    "Vance",
    "Whitlock",
    "Yarrow",
];

/// The first day customers are on the files: the quarter's first day.
pub const FROM: &str = "2026-09-01";
/// Regulars who stop coming stop after this day (at risk by the end of November).
pub const LAPSE_AFTER: &str = "2026-10-10";

/// One made-up customer of a place.
#[derive(Clone, Debug)]
pub struct Regular {
    pub first: String,
    pub last: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Days between visits; 0 for a one-time visit on `once`.
    pub every: i64,
    pub phase: i64,
    pub once: Option<String>,
    pub lapses: bool,
}

fn seed_of(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A place's customers, the same every run.
pub fn pool(place: &str) -> Vec<Regular> {
    let mut rng = Rng::new(seed_of(place));
    let n = rng.range(150, 299);
    (0..n)
        .map(|i| {
            let first = (*rng.pick(FIRST)).to_string();
            let last = (*rng.pick(LAST)).to_string();
            let every = match rng.range(0, 99) {
                0..=14 => 7,
                15..=39 => 14,
                40..=69 => 30,
                70..=89 => 60,
                _ => 0,
            };
            // Most give an email; a quarter give a phone too, some a phone only.
            let email = (!rng.chance(12)).then(|| {
                format!(
                    "{}.{}.{}{}@example.com",
                    first.to_lowercase(),
                    last.to_lowercase(),
                    place,
                    i
                )
            });
            let phone = (email.is_none() || rng.chance(25))
                .then(|| format!("214-555-01{:02}", rng.range(0, 99)));
            Regular {
                once: (every == 0).then(|| add_days(FROM, rng.range(0, 89) as i64)),
                phase: if every > 0 {
                    rng.range(0, every as u64 - 1) as i64
                } else {
                    0
                },
                lapses: (every == 7 || every == 14) && rng.chance(15),
                first,
                last,
                email,
                phone,
                every,
            }
        })
        .collect()
}

/// Who of `pool` comes in on `date` (the place is open that day), counting from
/// `from` ([`FROM`] for the quarter; earlier for the years of history).
pub fn visitors<'a>(pool: &'a [Regular], date: &str, from: &str) -> Vec<&'a Regular> {
    if date < from {
        return vec![];
    }
    let day = bos_core::localtime::day_number(date).expect("date");
    pool.iter()
        .filter(|r| match &r.once {
            Some(d) => d == date,
            None => (day + r.phase) % r.every == 0 && !(r.lapses && date > LAPSE_AFTER),
        })
        .collect()
}

/// Puts `who` on the lines of `sale`.
pub fn name_on(rows: &mut [PosFileRow], sale: &str, who: &Regular) {
    for r in rows.iter_mut().filter(|r| r.sale_id == sale) {
        r.customer_name = Some(format!("{} {}", who.first, who.last));
        r.customer_email = who.email.clone();
        r.customer_phone = who.phone.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contacts_are_reserved_for_fiction_and_the_pool_is_stable() {
        let a = pool("plano");
        assert!((150..300).contains(&a.len()));
        assert_eq!(a.len(), pool("plano").len());
        for r in &a {
            assert!(r.email.is_some() || r.phone.is_some());
            assert!(r
                .email
                .as_deref()
                .is_none_or(|e| e.ends_with("@example.com")));
            assert!(r.phone.as_deref().is_none_or(|p| {
                p.starts_with("214-555-01") && p[10..].parse::<u32>().is_ok_and(|n| n < 100)
            }));
        }
        assert!(a.iter().any(|r| r.lapses));
        assert!(a.iter().any(|r| r.once.is_some()));
        assert!(!visitors(&a, "2026-09-15", FROM).is_empty());
        assert!(visitors(&a, "2026-08-31", FROM).is_empty());
        assert!(!visitors(&a, "2024-03-15", "2024-01-01").is_empty());
    }
}
