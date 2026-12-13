// The test sign-in (#51, src/auth/e2e.ts) must never ship: a build made without
// VITE_E2E=1 must not contain its marker. Run after `npm run build`.
// Usage: node scripts/check-no-e2e.mjs [distDir]
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const dist = process.argv[2] ?? "dist";
const MARKER = "e2e-test-identity";
const found = [];
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path);
    else if (/\.(js|html|map)$/.test(name) && readFileSync(path, "utf8").includes(MARKER)) found.push(path);
  }
};
walk(dist);
if (found.length > 0) {
  console.error(`The test sign-in is in this build: ${found.join(", ")}. Build without VITE_E2E.`);
  process.exit(1);
}
console.log(`No test sign-in in ${dist}.`);
