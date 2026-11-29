import { execFile } from "node:child_process";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { expect, it } from "vitest";
import { MOCK_TOKEN, MockSolidtimeServer } from "../../tests/integration/mock-server.js";

const run = promisify(execFile);
const terminalDriver = fileURLToPath(new URL("timer-terminal.py", import.meta.url));

it("reads the CLI's local timer and stops it from the dashboard", async () => {
  const binary = process.env.SOLIDTIME_TUI_TEST_BIN;
  if (!binary) throw new Error("Set SOLIDTIME_TUI_TEST_BIN to the staged TUI executable.");
  // The installer creates a symlink. Resolve it just like the application's backend lookup.
  const bundledCli = path.join(
    path.dirname(await fs.realpath(binary)),
    ".backend",
    "dist",
    "cli.js",
  );

  const server = new MockSolidtimeServer();
  const work = await fs.mkdtemp(path.join(os.tmpdir(), "solidtime-tui-test-"));
  try {
    await server.start();
    const env = { ...process.env };
    for (const key of Object.keys(env)) {
      if (key.startsWith("SOLIDTIME_")) delete env[key];
    }
    // Fail if the TUI falls back to a different CLI on PATH.
    await fs.writeFile(path.join(work, "solidtime"), "#!/bin/sh\nexit 99\n", { mode: 0o755 });
    Object.assign(env, {
      TERM: "xterm-256color",
      PATH: [work, path.dirname(process.execPath), env.PATH ?? ""].join(path.delimiter),
      XDG_CONFIG_HOME: work,
      SOLIDTIME_CONFIG: path.join(work, "config.json"),
      SOLIDTIME_TRACK_DIR: path.join(work, "tracks"),
    });

    const cli = (args: string[]) =>
      run(process.execPath, [bundledCli, "--no-interactive", ...args], { env, timeout: 10000 });

    await cli(["login", "--url", server.baseUrl, "--token", MOCK_TOKEN]);
    const description = "CLI to TUI timer";
    const { stdout } = await cli(["track", "start", "--description", description, "--json"]);
    const started = JSON.parse(stdout) as { id: string; start: string };
    expect(started.id).toMatch(/^[a-z2-7]{8}$/);
    const trackFile = path.join(work, "tracks", `${started.id}.json`);
    await expect(fs.stat(trackFile)).resolves.toBeDefined();

    await run("python3", [terminalDriver, binary, description], { env, timeout: 20000 });

    const tracks = await cli(["track", "list", "--json"]);
    expect(JSON.parse(tracks.stdout)).toEqual([]);
    await expect(fs.stat(trackFile)).rejects.toMatchObject({ code: "ENOENT" });
    const { entries, requests } = await server.getState();
    const saved = entries.filter((entry) => entry.description === description);
    expect(saved).toEqual([
      expect.objectContaining({ start: started.start, end: expect.any(String) }),
    ]);
    expect(
      requests.filter(({ method, url }) => method === "POST" && url.endsWith("/time-entries")),
    ).toHaveLength(1);
  } finally {
    await server.stop();
    await fs.rm(work, { recursive: true, force: true });
  }
}, 30000);
