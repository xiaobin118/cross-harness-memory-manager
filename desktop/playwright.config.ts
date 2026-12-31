import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./tests",
  timeout: 90_000,
  expect: { timeout: 12_000 },
  use: {
    baseURL: "http://127.0.0.1:1421",
    viewport: { width: 1320, height: 840 },
    channel: process.env.CHROMIUM_CHANNEL,
    locale: "zh-CN",
  },
  webServer: {
    command: "npx --no-install vite preview --host 127.0.0.1 --port 1421 --strictPort",
    url: "http://127.0.0.1:1421",
    timeout: 90_000,
  },
});
