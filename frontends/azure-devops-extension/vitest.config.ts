// Tests and the 70% line floor (docs/adr/0018-test-coverage-threshold.md) of azure-devops-extension.
// Plan: docs/plans/pending/0004-wave-4-reach.md, Steps 7 and 8.
import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    include: ['test/**/*.test.ts'],
    testTimeout: 60_000,
    coverage: {
      provider: 'v8',
      include: ['src/**/*.ts'],
      reporter: ['text', 'lcov'],
      thresholds: { lines: 70 },
    },
  },
});
