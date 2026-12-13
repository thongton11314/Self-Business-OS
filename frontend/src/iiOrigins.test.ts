// The Internet Identity alternative origins file (#37) ships with every build.
import origins from "../public/.well-known/ii-alternative-origins?raw";
import headersFile from "../public/_headers?raw";

test("the alternative origins file lists at most 10 https origins and nothing else", () => {
  const file = JSON.parse(origins) as { alternativeOrigins: unknown };
  expect(Object.keys(file)).toEqual(["alternativeOrigins"]);
  const list = file.alternativeOrigins as string[];
  expect(Array.isArray(list)).toBe(true);
  expect(list.length).toBeLessThanOrEqual(10);
  for (const o of list) {
    expect(new URL(o).origin).toBe(o);
    expect(o.startsWith("https://")).toBe(true);
  }
});

test("it is served as JSON that Internet Identity can read, not as the app shell", () => {
  const block = headersFile.split(/\n(?=\S)/).find((b) => b.startsWith("/.well-known/ii-alternative-origins"));
  expect(block).toBeDefined();
  expect(block).toMatch(/^\s+Content-Type: application\/json$/m);
  expect(block).toMatch(/^\s+Access-Control-Allow-Origin: \*$/m);
});
