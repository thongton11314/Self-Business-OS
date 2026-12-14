// The translation Action's checks (#273); the Claude call itself is not run here.
import { expect, test } from "vitest";
// @ts-expect-error: plain JavaScript script without type declarations
import { merged, problems, sourceHash, todoKeys } from "../../scripts/translate-vi.mjs";
import { sourceHash as appHash } from ".";

const en = { "a.hello": "Hello {name}", "a.bye": "Goodbye", "a.new": "New text" };

test("the script hashes English the same way as the app", () => {
  for (const s of ["", "Hello {name}", "Tiếng Việt", "Owner"]) expect(sourceHash(s)).toBe(appHash(s));
});

test("only missing or changed English is sent", () => {
  const vi = {
    "a.hello": { text: "Xin chào {name}", source: sourceHash("Hello {name}") },
    "a.bye": { text: "Tạm biệt", source: sourceHash("Bye") },
  };
  expect(todoKeys(en, vi)).toEqual(["a.bye", "a.new"]);
  expect(todoKeys({ "a.hello": "Hello {name}" }, vi)).toEqual([]);
});

test("an answer must cover each key once with the same placeholders", () => {
  expect(problems(["a.hello"], en, { "a.hello": "Xin chào {name}" })).toEqual([]);
  expect(problems(["a.hello"], en, { "a.hello": "Xin chào {ten}" })).toEqual(["a.hello: placeholders {ten} instead of {name}"]);
  expect(problems(["a.hello", "a.bye"], en, { "a.hello": "Xin chào {name}", "a.x": "?" })).toEqual(["a.bye: missing", "a.x: not asked for"]);
  expect(problems(["a.bye"], en, ["Tạm biệt"])).toEqual(["the answer is not a JSON object"]);
});

test("the new catalog keeps order, adds new keys and drops removed ones", () => {
  const vi = { "a.gone": { text: "Cũ", source: "00000000" }, "a.bye": { text: "Tạm biệt cũ", source: "00000000" }, "a.hello": { text: "Xin chào {name}", source: sourceHash("Hello {name}") } };
  const next = merged(en, vi, { "a.bye": "Tạm biệt", "a.new": "Văn bản mới" });
  expect(Object.keys(next)).toEqual(["a.bye", "a.hello", "a.new"]);
  expect(next["a.bye"]).toEqual({ text: "Tạm biệt", source: sourceHash("Goodbye") });
  expect(next["a.hello"]).toBe(vi["a.hello"]);
});
