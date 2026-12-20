import { defineConfig } from "@playwright/test";
export default defineConfig({
  testDir: "e2e",
  timeout: 60000,
  workers: 1,
  globalSetup: "./e2e/start.ts",
  use: {
    baseURL: "http://127.0.0.1:8096",
    channel: process.platform === "win32" ? "chrome" : undefined,
    locale: "zh-CN",
    viewport: { width: 1366, height: 920 },
    trace: "retain-on-failure",
  },
});
