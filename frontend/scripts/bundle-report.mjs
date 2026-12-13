// Bundle size report (#52; budgets come with #44).
// Reads dist/ after `npm run build` and prints a Markdown table of gzipped
// sizes: what the first page load fetches (the entry script, its preloaded
// chunks and styles in index.html) and all JavaScript and CSS together.
// Usage: node scripts/bundle-report.mjs [distDir]
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { gzipSync } from "node:zlib";

const dist = process.argv[2] ?? "dist";
const html = readFileSync(join(dist, "index.html"), "utf8");

const initial = new Set();
for (const m of html.matchAll(/<(?:script|link)\b[^>]*?(?:src|href)="\/?([^"]+\.(?:js|css))"/g)) initial.add(m[1]);

const files = [];
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path);
    else if (/\.(js|css)$/.test(name)) files.push(path.slice(dist.length + 1));
  }
};
walk(dist);

const gz = (file) => gzipSync(readFileSync(join(dist, file)), { level: 9 }).length;
const kb = (bytes) => `${(bytes / 1024).toFixed(1)} KB`;
const sizes = new Map(files.map((f) => [f, gz(f)]));
const sum = (list) => list.reduce((n, f) => n + (sizes.get(f) ?? 0), 0);

const initialFiles = [...initial].filter((f) => sizes.has(f));
const largest = [...sizes].sort((a, b) => b[1] - a[1]).slice(0, 5);

const lines = [
  "### Frontend bundle (gzipped)",
  "",
  "| | Size |",
  "|---|---:|",
  `| First page load (${initialFiles.length} files) | ${kb(sum(initialFiles))} |`,
  `| All JavaScript and CSS (${files.length} files) | ${kb(sum(files))} |`,
  "",
  "Largest files:",
  "",
  ...largest.map(([f, n]) => `- \`${f}\`: ${kb(n)}${initial.has(f) ? " (first load)" : ""}`),
];
console.log(lines.join("\n"));
