import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["tui/tests/cli-compat.ts"],
  },
});
