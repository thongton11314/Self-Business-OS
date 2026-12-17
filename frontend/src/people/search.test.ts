import { fold, personMatch, searchPeople } from "./search";

const ID = "rrkah-fqaaa-aaaaa-aaaaq-cai";
const mai = { display_name: "Nguyễn Thị Mai", work_email: "mai@shop.example", work_phone: "(512) 555-0101", principal: ID };
const dao = { display_name: "Đào Bảo", work_email: undefined, work_phone: undefined, principal: undefined };

test("folds case and Vietnamese accents", () => {
  expect(fold("Nguyễn ĐÀO")).toBe("nguyen dao");
});

test("matches on any part of the name, case and accents ignored", () => {
  expect(personMatch(mai, "mai")).toBe("name");
  expect(personMatch(mai, "  NGUYEN  ")).toBe("name");
  expect(personMatch(mai, "Thị")).toBe("name");
  expect(personMatch(dao, "dao")).toBe("name");
  expect(personMatch(dao, "zed")).toBeNull();
});

test("an empty search matches everyone", () => {
  expect(personMatch(dao, "")).toBe("name");
  expect(personMatch(dao, "   ")).toBe("name");
});

test("matches the work email", () => {
  expect(personMatch(mai, "MAI@")).toBe("email");
  expect(personMatch(mai, "shop.example")).toBe("email");
});

test("matches the phone on its digits, however it's written", () => {
  for (const q of ["555 0101", "512.555.0101", "(512) 555-0101", "5125550101", "+1 512", "0101"]) {
    expect(personMatch({ ...mai, display_name: "X" }, q)).toBe(q === "+1 512" ? null : "phone");
  }
  // Too few digits, or letters mixed in, aren't a phone search.
  expect(personMatch(mai, "51")).toBeNull();
  expect(personMatch(mai, "a512")).toBeNull();
  expect(personMatch(mai, "---")).toBeNull();
  expect(personMatch(dao, "5550101")).toBeNull();
});

test("matches the sign-in ID, whole or in part, dashes ignored", () => {
  expect(personMatch(mai, ID)).toBe("id");
  expect(personMatch(mai, ID.toUpperCase())).toBe("id");
  expect(personMatch(mai, "fqaaa-aaaaa")).toBe("id");
  expect(personMatch(mai, "fqaaaaaaaa")).toBe("id");
  expect(personMatch(mai, "aaq-cai")).toBe("id");
  // Short text isn't an ID search, so names don't match random IDs.
  expect(personMatch(mai, "rrka")).toBeNull();
  expect(personMatch(dao, "rrkah")).toBeNull();
});

test("keeps the order and says what each matched on", () => {
  const people = [mai, dao, { ...dao, display_name: "Zed", work_email: "zed@shop.example" }];
  expect(searchPeople(people, "shop").map((f) => [f.person.display_name, f.matched])).toEqual([
    ["Nguyễn Thị Mai", "email"],
    ["Zed", "email"],
  ]);
  expect(searchPeople(people, "")).toHaveLength(3);
});
