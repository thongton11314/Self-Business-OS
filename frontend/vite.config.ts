import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Set by e2e/replica.mjs; the config runs in Node, which the app's tsconfig doesn't type.
const gateway = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.E2E_GATEWAY;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  // Browser tests (#51): `vite preview` forwards canister calls to the local replica.
  preview: gateway ? { proxy: { "/api": { target: gateway, changeOrigin: true } } } : undefined,
  build: {
    outDir: "dist",
    // Stable file names inside dist keep asset uploads small between releases.
    sourcemap: false,
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test-setup.ts"],
    // Browser tests run under Playwright (`npm run e2e`), not Vitest.
    include: ["src/**/*.test.{ts,tsx}"],
    // `npm run coverage` (#52): line coverage for the CI summary; no threshold yet.
    coverage: {
      provider: "v8",
      include: ["src/**/*.{ts,tsx}"],
      exclude: ["src/bindings/**", "src/**/*.test.{ts,tsx}", "src/test-setup.ts"],
      reporter: ["text-summary", "json-summary"],
    },
  },
});
