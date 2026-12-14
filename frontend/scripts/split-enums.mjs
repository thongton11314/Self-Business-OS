// Moves the Candid enums out of the generated organization bindings into
// `enums.ts` (#359). The bindings' Organization class is most of the first page
// load; menus, roles and the session only need the enums, so they import
// `bindings/organization/enums` and the class loads with the signed-in app.
// organization.ts re-exports the enums, so other imports keep working.
// Runs after icp-bindgen in `npm run bindings`.
import { readFileSync, writeFileSync } from "node:fs";

const dir = process.argv[2] ?? "src/bindings/organization";
const file = `${dir}/organization.ts`;
const src = readFileSync(file, "utf8");
const lines = src.split("\n");
const enums = [];
const names = [];
const rest = [];
for (let i = 0; i < lines.length; i++) {
  const m = /^export enum (\w+) \{/.exec(lines[i]);
  if (!m) {
    rest.push(lines[i]);
    continue;
  }
  names.push(m[1]);
  while (true) {
    enums.push(lines[i]);
    if (lines[i] === "}") break;
    i++;
    if (i >= lines.length) throw new Error(`enum ${m[1]} has no end`);
  }
}
if (names.length === 0) {
  if (src.includes('from "./enums"')) process.exit(0); // already split
  throw new Error("No enums found: did icp-bindgen change its output?");
}
const header = "/* eslint-disable */\n\n// @ts-nocheck\n\n// Generated from organization.ts by scripts/split-enums.mjs. Do not edit.\n\n";
writeFileSync(`${dir}/enums.ts`, header + enums.join("\n") + "\n");
// Imports go after the generated file's own import lines.
const firstImport = rest.findIndex((l) => l.startsWith("import "));
const at = firstImport < 0 ? 0 : firstImport;
rest.splice(at, 0, `import { ${names.join(", ")} } from "./enums";`, `export * from "./enums";`);
writeFileSync(file, rest.join("\n"));
console.log(`Moved ${names.length} enums to ${dir}/enums.ts`);
