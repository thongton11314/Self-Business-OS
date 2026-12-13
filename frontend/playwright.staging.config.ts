// Staging smoke (#188): run after each staging deploy against the live app,
// read-only. STAGING_URL is the staging frontend, such as https://<id>.icp0.io.
import { defineConfig, devices } from "@playwright/test";

const baseURL = process.env.STAGING_URL;
if (!baseURL) throw new Error("Set STAGING_URL to the staging app's address.");

export default defineConfig({
  testDir: "e2e/staging",
  fullyParallel: false,
  workers: 1,
  retries: 1,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  // Mainnet calls take 1 to 2 s each.
  timeout: 180_000,
  expect: { timeout: 30_000 },
  use: {
    baseURL,
    trace: "off",
    launchOptions: process.env.PW_CHROMIUM ? { executablePath: process.env.PW_CHROMIUM } : {},
  },
  projects: [
    { name: "phone", use: { ...devices["Pixel 7"] } },
    { name: "desktop", use: { ...devices["Desktop Chrome"], viewport: { width: 1280, height: 800 } } },
  ],
});
