import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  build: {
    outDir: "dist",
    // Stable file names inside dist keep asset uploads small between releases.
    sourcemap: false,
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test-setup.ts"],
    // `npm run coverage` (#52): line coverage for the CI summary; no threshold yet.
    coverage: {
      provider: "v8",
      include: ["src/**/*.{ts,tsx}"],
      exclude: ["src/bindings/**", "src/**/*.test.{ts,tsx}", "src/test-setup.ts"],
      reporter: ["text-summary", "json-summary"],
    },
  },
});
