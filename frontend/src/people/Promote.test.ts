import { Principal } from "@icp-sdk/core/principal";
import { expect, test } from "vitest";
import { RoleKey, type OwnersView } from "../bindings/organization/organization";
import { promotions } from "./Promote";

const p = (t: string) => Principal.fromText(t);
const ME = "aaaaa-aa";
const LAN = "2vxsx-fae";
const ADMIN = "rrkah-fqaaa-aaaaa-aaaaq-cai";
const view = (owners: string[], admins: string[]): OwnersView =>
  ({
    owners: owners.map((o) => ({ principal: p(o), name: o, email_confirmed: true })),
    admins: admins.map((a) => ({ principal: p(a), name: a, email_confirmed: true })),
    waiting: [],
  }) as unknown as OwnersView;

test("0094 point 10: who sees Make Global Admin and Make owner", () => {
  // An owner while there is no Global Admin sees both.
  expect(promotions(ME, [RoleKey.Owner], { principal: LAN }, view([ME], []))).toEqual({ admin: true, owner: true });
  // Once there is a Global Admin, an owner only offers ownership.
  expect(promotions(ME, [RoleKey.Owner], { principal: LAN }, view([ME], [ADMIN]))).toEqual({ admin: false, owner: true });
  // A Global Admin sees both.
  expect(promotions(ME, [RoleKey.Admin], { principal: LAN }, view([ADMIN], [ME]))).toEqual({ admin: true, owner: true });
  // Others see neither; nobody promotes themselves or someone not linked.
  expect(promotions(ME, [RoleKey.HrManager], { principal: LAN }, view([ADMIN], []))).toEqual({ admin: false, owner: false });
  expect(promotions(ME, [RoleKey.Owner], { principal: ME }, view([ME], []))).toEqual({ admin: false, owner: false });
  expect(promotions(ME, [RoleKey.Owner], { principal: undefined }, view([ME], []))).toEqual({ admin: false, owner: false });
  // Someone already an owner or a Global Admin isn't offered it again.
  expect(promotions(ME, [RoleKey.Admin], { principal: LAN }, view([LAN], [ME, LAN]))).toEqual({ admin: false, owner: false });
});
