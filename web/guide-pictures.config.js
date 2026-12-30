// @ts-check
/** Draws the pictures of the help: `npm run guide:pictures`, after `cargo build -p yw-server`. */
import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: 'e2e',
  testMatch: 'guide-pictures.js',
  fullyParallel: true,
  reporter: 'list',
  use: { browserName: 'chromium' },
});
