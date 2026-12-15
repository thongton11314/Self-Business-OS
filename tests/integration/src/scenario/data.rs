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
}

pub struct Place {
    pub key: &'static str,
    pub name: &'static str,
    pub address: &'static str,
    /// Monthly rent, in cents.
    pub rent_cents: u64,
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
            },
            Place {
                key: "frisco",
                name: "Lotus Petal Frisco",
                address: "9350 Preston Rd, Frisco, TX 75033",
                rent_cents: 610_000,
            },
            Place {
                key: "richardson",
                name: "Lotus Petal Richardson",
                address: "1280 E Campbell Rd, Richardson, TX 75081",
                rent_cents: 450_000,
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
            },
            Place {
                key: "south-congress",
                name: "Golden Crumb South Congress",
                address: "1604 S Congress Ave, Austin, TX 78704",
                rent_cents: 570_000,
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
        }],
        sells: Sells::Services,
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

const ALL: &[&str] = &["lotus", "crumb", "bluebonnet"];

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
