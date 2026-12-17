//! The scenario's cast: companies, places, people, vendors and clients.
//!
//! Every name here is made up. Addresses are invented street numbers in real
//! Texas cities so the map has somewhere to put pins; emails use the reserved
//! `example.com` domain; tax ids start with `99-0431`, which marks scenario
//! companies (see `docs/scenario.md` for finding and removing them).

use organization::api::RoleKey;

pub struct Company {
    pub key: &'static str,
    pub name: &'static str,
    pub tax_id: &'static str,
    /// Business lines (product lines) this company sells.
    pub lines: &'static [&'static str],
    pub places: &'static [Place],
    /// Kind of sales: point-of-sale files per location, or client invoices.
    pub sells: Sells,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sells {
    /// Walk-in services: nails and spa (no sales tax on services, tips on cards).
    Salon,
    /// Bakery and coffee counter (8.25% sales tax, small tips).
    Bakery,
    /// Bookkeeping for business clients, billed by the hour.
    Services,
    /// Neighborhood bar: drinks and bar food in the evening (8.25% sales tax,
    /// card tips around 20%), closed Mondays.
    Bar,
}

impl Sells {
    /// Shops with a counter, a drawer and a point-of-sale file every night.
    pub fn is_shop(self) -> bool {
        self != Sells::Services
    }
}

pub struct Place {
    pub key: &'static str,
    pub name: &'static str,
    pub address: &'static str,
    /// Monthly rent, in cents.
    pub rent_cents: u64,
    /// Map pin (latitude and longitude in millionths of a degree), roughly
    /// where the invented street number would be.
    pub pin: (i64, i64),
}

pub const TZ: &str = "America/Chicago";

pub const COMPANIES: &[Company] = &[
    Company {
        key: "lotus",
        name: "Lotus Petal Nails & Spa LLC",
        tax_id: "99-0431001",
        lines: &["Nail services", "Spa services"],
        places: &[
            Place {
                key: "plano",
                name: "Lotus Petal Plano",
                address: "4120 W Park Blvd, Plano, TX 75093",
                rent_cents: 520_000,
                pin: (33_027_100, -96_779_500),
            },
            Place {
                key: "frisco",
                name: "Lotus Petal Frisco",
                address: "9350 Preston Rd, Frisco, TX 75033",
                rent_cents: 610_000,
                pin: (33_133_600, -96_806_200),
            },
            Place {
                key: "richardson",
                name: "Lotus Petal Richardson",
                address: "1280 E Campbell Rd, Richardson, TX 75081",
                rent_cents: 450_000,
                pin: (32_976_300, -96_700_900),
            },
        ],
        sells: Sells::Salon,
    },
    Company {
        key: "crumb",
        name: "Golden Crumb Bakery LLC",
        tax_id: "99-0431002",
        lines: &["Bakery", "Coffee bar", "Wholesale"],
        places: &[
            Place {
                key: "deep-ellum",
                name: "Golden Crumb Deep Ellum",
                address: "2817 Elm St, Dallas, TX 75226",
                rent_cents: 480_000,
                pin: (32_784_000, -96_783_700),
            },
            Place {
                key: "south-congress",
                name: "Golden Crumb South Congress",
                address: "1604 S Congress Ave, Austin, TX 78704",
                rent_cents: 570_000,
                pin: (30_248_900, -97_749_800),
            },
        ],
        sells: Sells::Bakery,
    },
    Company {
        key: "bluebonnet",
        name: "Bluebonnet Books & Tax Co.",
        tax_id: "99-0431003",
        lines: &["Bookkeeping"],
        places: &[Place {
            key: "houston",
            name: "Bluebonnet Houston Office",
            address: "2400 Westheimer Rd, Houston, TX 77098",
            rent_cents: 280_000,
            pin: (29_742_600, -95_416_700),
        }],
        sells: Sells::Services,
    },
    Company {
        key: "taproom",
        name: "Lone Star Taproom LLC",
        tax_id: "99-0431004",
        lines: &["Bar", "Kitchen"],
        places: &[
            Place {
                key: "greenville",
                name: "Lone Star Taproom Lower Greenville",
                address: "1915 Greenville Ave, Dallas, TX 75206",
                rent_cents: 690_000,
                pin: (32_813_900, -96_770_100),
            },
            Place {
                key: "fort-worth",
                name: "Lone Star Taproom Magnolia",
                address: "1220 W Magnolia Ave, Fort Worth, TX 76104",
                rent_cents: 540_000,
                pin: (32_730_400, -97_337_900),
            },
        ],
        sells: Sells::Bar,
    },
];

/// Where a person works and what they may do.
pub struct Person {
    pub slug: &'static str,
    pub name: &'static str,
    pub role: RoleKey,
    /// Company keys their role covers (leadership) ...
    pub companies: &'static [&'static str],
    /// ... or the one place it covers (managers and staff).
    pub place: Option<&'static str>,
    /// Job title name (see [`TITLES`]).
    pub title: &'static str,
    /// Hourly pay in cents (inside the title's range).
    pub pay_cents: u64,
}

const ALL: &[&str] = &["lotus", "crumb", "bluebonnet", "taproom"];

/// The runner: the Admin the owner adds; every other step starts from here.
pub const RUNNER: &str = "avery-quinn";

pub const PEOPLE: &[Person] = &[
    Person {
        slug: RUNNER,
        name: "Avery Quinn",
        role: RoleKey::Admin,
        companies: &[],
        place: None,
        title: "Operations admin",
        pay_cents: 3_400,
    },
    Person {
        slug: "linh-tran",
        name: "Linh Tran",
        role: RoleKey::HrManager,
        companies: ALL,
        place: None,
        title: "HR manager",
        pay_cents: 3_200,
    },
    Person {
        slug: "morgan-ellis",
        name: "Morgan Ellis",
        role: RoleKey::FinanceController,
        companies: ALL,
        place: None,
        title: "Finance controller",
        pay_cents: 4_800,
    },
    Person {
        slug: "priya-nair",
        name: "Priya Nair",
        role: RoleKey::Accountant,
        companies: ALL,
        place: None,
        title: "Staff accountant",
        pay_cents: 3_600,
    },
    Person {
        slug: "daniel-okafor",
        name: "Daniel Okafor",
        role: RoleKey::Cpa,
        companies: ALL,
        place: None,
        title: "Outside CPA",
        pay_cents: 0,
    },
    Person {
        slug: "tina-vo",
        name: "Tina Vo",
        role: RoleKey::LocationManager,
        companies: &[],
        place: Some("plano"),
        title: "Salon manager",
        pay_cents: 2_600,
    },
    Person {
        slug: "kevin-pham",
        name: "Kevin Pham",
        role: RoleKey::LocationManager,
        companies: &[],
        place: Some("frisco"),
        title: "Salon manager",
        pay_cents: 2_600,
    },
    Person {
        slug: "rosa-delgado",
        name: "Rosa Delgado",
        role: RoleKey::LocationManager,
        companies: &[],
        place: Some("richardson"),
        title: "Salon manager",
        pay_cents: 2_500,
    },
    Person {
        slug: "marcus-reed",
        name: "Marcus Reed",
        role: RoleKey::LocationManager,
        companies: &[],
        place: Some("deep-ellum"),
        title: "Bakery manager",
        pay_cents: 2_400,
    },
    Person {
        slug: "hannah-kim",
        name: "Hannah Kim",
        role: RoleKey::LocationManager,
        companies: &[],
        place: Some("south-congress"),
        title: "Bakery manager",
        pay_cents: 2_400,
    },
    Person {
        slug: "samuel-adeyemi",
        name: "Samuel Adeyemi",
        role: RoleKey::LocationManager,
        companies: &[],
        place: Some("houston"),
        title: "Office manager",
        pay_cents: 3_000,
    },
    Person {
        slug: "jake-whitfield",
        name: "Jake Whitfield",
        role: RoleKey::LocationManager,
        companies: &[],
        place: Some("greenville"),
        title: "Bar manager",
        pay_cents: 2_700,
    },
    Person {
        slug: "carmen-ruiz",
        name: "Carmen Ruiz",
        role: RoleKey::LocationManager,
        companies: &[],
        place: Some("fort-worth"),
        title: "Bar manager",
        pay_cents: 2_650,
    },
    Person {
        slug: "mai-nguyen",
        name: "Mai Nguyen",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("plano"),
        title: "Nail technician",
        pay_cents: 1_700,
    },
    Person {
        slug: "jessica-lam",
        name: "Jessica Lam",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("plano"),
        title: "Nail technician",
        pay_cents: 1_650,
    },
    Person {
        slug: "anh-le",
        name: "Anh Le",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("frisco"),
        title: "Nail technician",
        pay_cents: 1_700,
    },
    Person {
        slug: "brianna-cole",
        name: "Brianna Cole",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("frisco"),
        title: "Spa therapist",
        pay_cents: 2_000,
    },
    Person {
        slug: "thu-ha",
        name: "Thu Ha",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("richardson"),
        title: "Nail technician",
        pay_cents: 1_600,
    },
    Person {
        slug: "olivia-grant",
        name: "Olivia Grant",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("richardson"),
        title: "Spa therapist",
        pay_cents: 1_950,
    },
    Person {
        slug: "diego-santos",
        name: "Diego Santos",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("deep-ellum"),
        title: "Baker",
        pay_cents: 1_800,
    },
    Person {
        slug: "emily-chen",
        name: "Emily Chen",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("deep-ellum"),
        title: "Barista",
        pay_cents: 1_500,
    },
    Person {
        slug: "noah-patel",
        name: "Noah Patel",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("south-congress"),
        title: "Baker",
        pay_cents: 1_800,
    },
    Person {
        slug: "grace-holt",
        name: "Grace Holt",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("south-congress"),
        title: "Barista",
        pay_cents: 1_500,
    },
    Person {
        slug: "ethan-brooks",
        name: "Ethan Brooks",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("houston"),
        title: "Bookkeeper",
        pay_cents: 2_800,
    },
    Person {
        slug: "sofia-ramirez",
        name: "Sofia Ramirez",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("houston"),
        title: "Bookkeeper",
        pay_cents: 2_700,
    },
    Person {
        slug: "tyler-boone",
        name: "Tyler Boone",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("greenville"),
        title: "Bartender",
        pay_cents: 1_200,
    },
    Person {
        slug: "kayla-moss",
        name: "Kayla Moss",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("greenville"),
        title: "Server",
        pay_cents: 1_000,
    },
    Person {
        slug: "luis-herrera",
        name: "Luis Herrera",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("fort-worth"),
        title: "Bartender",
        pay_cents: 1_200,
    },
    Person {
        slug: "megan-price",
        name: "Megan Price",
        role: RoleKey::Staff,
        companies: &[],
        place: Some("fort-worth"),
        title: "Server",
        pay_cents: 1_000,
    },
];

/// Job titles: (name, pay min, pay max, billable, bill rate) in cents per hour.
pub const TITLES: &[(&str, u64, u64, bool, Option<u64>)] = &[
    ("Operations admin", 2_800, 4_500, false, None),
    ("HR manager", 2_600, 4_000, false, None),
    ("Finance controller", 4_000, 6_000, false, None),
    ("Staff accountant", 2_800, 4_200, false, None),
    ("Outside CPA", 0, 0, false, None),
    ("Salon manager", 2_200, 3_000, false, None),
    ("Bakery manager", 2_000, 2_800, false, None),
    ("Office manager", 2_600, 3_600, false, None),
    ("Nail technician", 1_400, 2_000, false, None),
    ("Spa therapist", 1_600, 2_400, false, None),
    ("Baker", 1_500, 2_200, false, None),
    ("Barista", 1_300, 1_800, false, None),
    ("Bookkeeper", 2_400, 3_400, true, Some(9_500)),
    ("Bar manager", 2_200, 3_200, false, None),
    ("Bartender", 900, 1_600, false, None),
    ("Server", 800, 1_400, false, None),
];

/// Vendors: (company, name, email, terms days).
pub const VENDORS: &[(&str, &str, &str, u32)] = &[
    (
        "lotus",
        "Prairie Commercial Properties",
        "leasing@prairie-cp.example.com",
        0,
    ),
    (
        "lotus",
        "Glossworks Salon Supply",
        "orders@glossworks.example.com",
        14,
    ),
    (
        "lotus",
        "North Texas Power & Light",
        "billing@ntpl.example.com",
        20,
    ),
    (
        "crumb",
        "Prairie Commercial Properties",
        "leasing@prairie-cp.example.com",
        0,
    ),
    (
        "crumb",
        "Lone Star Mills",
        "ar@lonestarmills.example.com",
        14,
    ),
    (
        "crumb",
        "Hill Country Dairy",
        "billing@hcdairy.example.com",
        14,
    ),
    (
        "crumb",
        "North Texas Power & Light",
        "billing@ntpl.example.com",
        20,
    ),
    (
        "taproom",
        "Prairie Commercial Properties",
        "leasing@prairie-cp.example.com",
        0,
    ),
    (
        "taproom",
        "Trinity Beverage Distributors",
        "orders@trinitybev.example.com",
        14,
    ),
    (
        "taproom",
        "North Texas Power & Light",
        "billing@ntpl.example.com",
        20,
    ),
    (
        "bluebonnet",
        "Gulf Coast Office Suites",
        "rent@gcos.example.com",
        0,
    ),
    (
        "bluebonnet",
        "LedgerCloud Software",
        "billing@ledgercloud.example.com",
        30,
    ),
];

/// Clients billed by the hour by Bluebonnet, and Golden Crumb's wholesale café.
pub struct Client {
    pub company: &'static str,
    pub name: &'static str,
    pub email: &'static str,
    pub hourly_cents: u64,
    pub place: &'static str,
}

pub const CLIENTS: &[Client] = &[
    Client {
        company: "bluebonnet",
        name: "Magnolia Dental Group",
        email: "office@magnoliadental.example.com",
        hourly_cents: 9_500,
        place: "houston",
    },
    Client {
        company: "bluebonnet",
        name: "Bayou City Movers",
        email: "ap@bayoucitymovers.example.com",
        hourly_cents: 9_500,
        place: "houston",
    },
    Client {
        company: "bluebonnet",
        name: "Rice Village Florist",
        email: "owner@ricevillageflorist.example.com",
        hourly_cents: 8_500,
        place: "houston",
    },
    Client {
        company: "crumb",
        name: "Trinity Grove Café",
        email: "orders@trinitygrove.example.com",
        hourly_cents: 0,
        place: "deep-ellum",
    },
];

pub fn company(key: &str) -> &'static Company {
    COMPANIES.iter().find(|c| c.key == key).expect("company")
}

/// The company a place belongs to.
pub fn company_of_place(place: &str) -> &'static Company {
    COMPANIES
        .iter()
        .find(|c| c.places.iter().any(|p| p.key == place))
        .expect("place")
}

/// On staging nobody can sign as the owner, so a second accountant is the
/// second person on the bank inbox there (#211). The local run has the owner do
/// it (#435, decision 0054).
pub const LIVE_SECOND_ACCOUNTANT: Person = Person {
    slug: "hoa-bui",
    name: "Hoa Bui",
    role: RoleKey::Accountant,
    companies: ALL,
    place: None,
    title: "Staff accountant",
    pay_cents: 3_400,
};

pub fn person(slug: &str) -> &'static Person {
    PEOPLE.iter().find(|p| p.slug == slug).expect("person")
}

/// The manager of a place.
pub fn manager_of(place: &str) -> &'static str {
    PEOPLE
        .iter()
        .find(|p| p.role == RoleKey::LocationManager && p.place == Some(place))
        .expect("manager")
        .slug
}

/// Staff at a place.
pub fn staff_at(place: &str) -> Vec<&'static Person> {
    PEOPLE
        .iter()
        .filter(|p| p.role == RoleKey::Staff && p.place == Some(place))
        .collect()
}

/// Staff at a place on a date, after any move.
pub fn staff_on(place: &str, date: &str) -> Vec<&'static Person> {
    PEOPLE
        .iter()
        .filter(|p| p.role == RoleKey::Staff && place_on(p, date) == Some(place))
        // The server who resigns at 18:00 on the run's last day (version 11).
        .filter(|p| {
            p.slug != super::upkeep::LEAVER
                || date
                    <= super::add_days(super::END_DAY, super::upkeep::LEAVER_NOTICE_DAYS).as_str()
        })
        .collect()
}

/// The move between places (#524, decision 0072): HR asks on `asked_on` for a
/// technician to work at another salon from `first_day`.
pub struct Move {
    pub slug: &'static str,
    pub from: &'static str,
    pub to: &'static str,
    pub asked_on: &'static str,
    pub first_day: &'static str,
    pub reason: &'static str,
}

pub const MOVE: Move = Move {
    slug: "jessica-lam",
    from: "plano",
    to: "frisco",
    asked_on: "2026-11-09",
    first_day: "2026-11-16",
    reason: "Frisco is short a nail technician on weekends",
};

/// Where a person works on a date.
pub fn place_on(p: &Person, date: &str) -> Option<&'static str> {
    if p.slug == MOVE.slug && date >= MOVE.first_day {
        Some(MOVE.to)
    } else {
        p.place
    }
}

/// First day with published shifts and clock-ins at the shops (a Monday). The
/// bookkeepers clock in all quarter; shop teams from here, so Team hours (#535)
/// has a full month to show.
pub const SHIFTS_FROM: &str = "2026-11-02";

/// A shop person's shift on a weekday (0 = Monday), as minutes after local
/// midnight, or `None` on their days off. Five shifts a week; the Deep Ellum
/// baker works six long mornings, so Team hours shows overtime.
pub fn shift_for(p: &Person, sells: Sells, dow: i64) -> Option<(u16, u16)> {
    let idx = PEOPLE.iter().position(|q| q.slug == p.slug).unwrap_or(0) as i64;
    let off = |days: &[i64]| days.contains(&dow);
    match sells {
        Sells::Salon => {
            if off(&[idx % 7, (idx + 3) % 7]) {
                None
            } else if dow == 6 {
                Some((12 * 60, 17 * 60))
            } else {
                Some((10 * 60, 18 * 60))
            }
        }
        Sells::Bakery => {
            if p.slug == OVERTIME {
                (dow != 6).then_some((5 * 60 + 30, 13 * 60))
            } else if off(&[5 + idx % 2, (idx + 1) % 5]) {
                None
            } else if p.title == "Baker" {
                Some((5 * 60 + 30, 13 * 60 + 30))
            } else {
                Some((6 * 60 + 30, 14 * 60 + 30))
            }
        }
        // Closed Mondays.
        Sells::Bar => {
            if dow == 0 || off(&[1 + idx % 3]) {
                None
            } else {
                Some((16 * 60, 23 * 60 + 30))
            }
        }
        Sells::Services => None,
    }
}

/// Works six 7.5-hour mornings a week: 5 hours of overtime in each full week.
pub const OVERTIME: &str = "diego-santos";
