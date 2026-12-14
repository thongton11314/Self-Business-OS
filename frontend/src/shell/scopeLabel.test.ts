import { expect, test } from "vitest";
import { NodeKindKey } from "../bindings/organization/organization";
import { translate } from "../i18n";
import { scopeLabel } from "./ShellView";

const t = ((key: string, vars?: Record<string, string | number>) => translate("en", key as never, vars)) as never;

test("each switcher entry says whether it is the organization, a company or a location (#366)", () => {
  expect(scopeLabel({ id: 1n, label: "The One", name: "The One", kind: NodeKindKey.Organization, depth: 0 }, t)).toBe("Organization: The One");
  expect(scopeLabel({ id: 2n, label: "The One", name: "The One", kind: NodeKindKey.LegalEntity, depth: 1 }, t)).toBe("  Company: The One");
  expect(scopeLabel({ id: 3n, label: "The One - Provident", name: "The One - Provident", kind: NodeKindKey.Location, depth: 2 }, t)).toBe("    Location: The One - Provident");
});

test("an entry without a kind keeps its plain label", () => {
  expect(scopeLabel({ id: 1n, label: "Somewhere" }, t)).toBe("Somewhere");
});
