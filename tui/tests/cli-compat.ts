import { execFile } from "node:child_process";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { expect, it } from "vitest";
import {
  MEMBER_ACME,
  MOCK_TOKEN,
  MockSolidtimeServer,
  PROJ_A,
  PROJ_B,
  TASK_1,
} from "../../tests/integration/mock-server.js";

const run = promisify(execFile);
const terminalDriver = fileURLToPath(new URL("timer-terminal.py", import.meta.url));
type RunText = Promise<{ stdout: string; stderr: string }>;
type Step = { expect: string } | { send: string };

async function withDashboard(
  scenario: (fixture: {
    cli: (args: string[]) => RunText;
    terminal: (steps: Step[]) => RunText;
    server: MockSolidtimeServer;
    tracks: string;
    work: string;
  }) => Promise<void>,
) {
  const binary = process.env.SOLIDTIME_TUI_TEST_BIN;
  if (!binary) throw new Error("Set SOLIDTIME_TUI_TEST_BIN to the staged TUI executable.");
  const solidtime = path.join(path.dirname(binary), "solidtime");
  const server = new MockSolidtimeServer();
  const work = await fs.mkdtemp(path.join(os.tmpdir(), "solidtime-tui-test-"));
  const tracks = path.join(work, "tracks");
  try {
    await server.start();
    const env = { ...process.env };
    for (const key of Object.keys(env)) {
      if (key.startsWith("SOLIDTIME_")) delete env[key];
    }
    for (const command of ["solidtime", "solidtime-tui"]) {
      await fs.writeFile(path.join(work, command), "#!/bin/sh\nexit 99\n", { mode: 0o755 });
    }
    const fetchGuard = path.join(work, "local-only.mjs");
    await fs.writeFile(
      fetchGuard,
      `const mock = ${JSON.stringify(server.baseUrl)};
const fetchLocal = globalThis.fetch;
globalThis.fetch = (input, options) => {
  const url = new URL(input instanceof Request ? input.url : input);
  if (url.origin === mock) return fetchLocal(input, { ...options, redirect: "error" });
  if (url.href === "https://raw.githubusercontent.com/VidGuiCode/solidtime-cli/main/package.json") {
    return Promise.resolve(Response.json({ version: "999.0.0" }));
  }
  throw new Error("A test tried to access a non-fixture endpoint");
};`,
    );
    await fs.writeFile(
      path.join(work, "npm"),
      '#!/bin/sh\nprintf \'%s\\n\' "$@" > "$HOME/npm-arguments"\n',
      { mode: 0o755 },
    );
    Object.assign(env, {
      HOME: work,
      TERM: "xterm-256color",
      NODE_OPTIONS: `--import=${pathToFileURL(fetchGuard).href}`,
      PATH: [work, path.dirname(process.execPath), env.PATH ?? ""].join(path.delimiter),
      XDG_CONFIG_HOME: work,
      SOLIDTIME_CONFIG: path.join(work, "config.json"),
      SOLIDTIME_TRACK_DIR: tracks,
    });

    const cli = (args: string[]) =>
      run(solidtime, ["--no-interactive", ...args], { env, timeout: 10000, encoding: "utf8" });
    const terminal = (steps: Step[]) =>
      run("python3", [terminalDriver, JSON.stringify(steps), solidtime, "dashboard"], {
        env,
        timeout: 30000,
        encoding: "utf8",
      });

    await cli(["login", "--url", server.baseUrl, "--token", MOCK_TOKEN]);
    await scenario({ cli, terminal, server, tracks, work });
  } finally {
    await server.stop();
    await fs.rm(work, { recursive: true, force: true });
  }
}

it("reads the CLI's local timer and stops it from the dashboard", async () => {
  await withDashboard(async ({ cli, terminal, server, tracks }) => {
    const description = "CLI to TUI timer";
    const { stdout } = await cli(["track", "start", "--description", description, "--json"]);
    const started = JSON.parse(stdout) as { id: string; start: string };
    expect(started.id).toMatch(/^[a-z2-7]{8}$/);
    const trackFile = path.join(tracks, `${started.id}.json`);
    await expect(fs.stat(trackFile)).resolves.toBeDefined();

    await terminal([
      { expect: description },
      { send: "s" },
      { expect: "Stop and log this timer now?" },
      { send: "\r" },
      { expect: "Stopped ·" },
      { send: "q" },
    ]);

    const left = await cli(["track", "list", "--json"]);
    expect(JSON.parse(left.stdout)).toEqual([]);
    await expect(fs.stat(trackFile)).rejects.toMatchObject({ code: "ENOENT" });
    const { entries, requests } = await server.getState();
    expect(entries.filter((entry) => entry.description === description)).toEqual([
      expect.objectContaining({ start: started.start, end: expect.any(String) }),
    ]);
    expect(
      requests.filter(({ method, url }) => method === "POST" && url.endsWith("/time-entries")),
    ).toHaveLength(1);
  });
}, 35000);

it("discards only the confirmed local timer without creating a time entry", async () => {
  await withDashboard(async ({ cli, terminal, server, tracks }) => {
    const { stdout } = await cli([
      "track",
      "start",
      "--description",
      "Dummy discard timer",
      "--json",
    ]);
    const { id } = JSON.parse(stdout) as { id: string };
    const file = path.join(tracks, `${id}.json`);

    await terminal([
      { expect: "Dummy discard timer" },
      { send: "d" },
      { expect: "Discard local timer?" },
      { send: "\x1b" },
      { send: "q" },
    ]);
    await expect(fs.stat(file)).resolves.toBeDefined();

    await terminal([
      { expect: "Dummy discard timer" },
      { send: "d" },
      { expect: "Discard local timer?" },
      { send: "\r" },
      { expect: "Local timer discarded" },
      { send: "q" },
    ]);
    await expect(fs.stat(file)).rejects.toMatchObject({ code: "ENOENT" });
    const { requests } = await server.getState();
    expect(requests.filter(({ method }) => method === "POST")).toEqual([]);
  });
}, 35000);

it("only deletes the selected completed entry after confirmation in History", async () => {
  await withDashboard(async ({ cli, terminal, server }) => {
    const description = "Dummy history deletion";
    const { stdout } = await cli([
      "te",
      "create",
      "--description",
      description,
      "--start",
      "2026-01-15T10:00:00Z",
      "--end",
      "2026-01-15T11:00:00Z",
      "--json",
    ]);
    const { id } = JSON.parse(stdout) as { id: string };

    await terminal([
      { expect: "Synced" },
      { send: "/" },
      { expect: "Enter" },
      { send: `${description}\r` },
      { expect: description },
      { expect: "1 loaded" },
      { send: "d" },
      { expect: "Delete time entry?" },
      { expect: id },
      { send: "\r" },
      { expect: "No matching completed entries." },
      { send: "\x1b" },
      { send: "q" },
    ]);
    const { entries, requests } = await server.getState();
    expect(entries.some((entry) => entry.id === id)).toBe(false);
    expect(requests.filter(({ method }) => method === "DELETE")).toEqual([
      { method: "DELETE", url: expect.stringMatching(new RegExp(`/time-entries/${id}$`)) },
    ]);
  });
}, 35000);

type Schema = {
  path: string[];
  fields: { name: string; kind: string; required?: boolean; secret?: boolean }[];
  effect: "read" | "write" | "context";
};
type Fixture = Parameters<Parameters<typeof withDashboard>[0]>[0];

async function actions({ cli, terminal }: Fixture) {
  const { stdout } = await cli(["dashboard", "--action-schema"]);
  const schema = JSON.parse(stdout) as Schema[];
  return {
    schema,
    async run(
      name: string,
      fields: Record<string, string | boolean> = {},
      expected?: string,
      outcome: "Result" | "Action failed" = "Result",
      startup = "Synced",
    ) {
      const action = schema.find(({ path }) => path.join(" ") === name);
      if (!action) throw new Error(`Unknown action ${name}`);
      for (const key of Object.keys(fields)) {
        expect(action.fields.some((field) => field.name === key)).toBe(true);
      }
      const values = action.fields.map(({ name }) => {
        const value = fields[name];
        return value === true ? " " : typeof value === "string" ? value : "";
      });
      const steps: Step[] = [
        { expect: startup },
        { send: ":" },
        { expect: "account list" },
        { send: `${name}\r` },
        { expect: "Enter Run" },
        { send: `${values.join("\t")}\r` },
      ];
      if (action.effect !== "read" && !fields["--dry-run"]) {
        steps.push({ expect: "Run this action and apply changes?" }, { send: "\r" });
      }
      steps.push({ expect: `${outcome} · ${name}` });
      if (expected) steps.push({ expect: expected });
      steps.push(
        { send: "\x1b" },
        { expect: "Enter Run" },
        { send: "\x1b" },
        { expect: "Find" },
        { send: "\x1b" },
        { expect: "Running timers" },
        { send: "q" },
      );
      await terminal(steps);
    },
  };
}

it("exposes the CLI surface in the action catalog, including read-only and preview variants", async () => {
  await withDashboard(async (fixture) => {
    const dashboard = await actions(fixture);
    const expected = [
      "account list",
      "account remove",
      "account show",
      "account use",
      "client create",
      "client delete",
      "client list",
      "client update",
      "completion",
      "discover all",
      "discover clients",
      "discover context",
      "discover members",
      "discover projects",
      "discover tags",
      "discover tasks",
      "invitation create",
      "invitation delete",
      "invitation list",
      "invitation resend",
      "login",
      "logout",
      "member list",
      "member update",
      "organization list",
      "organization show",
      "organization update",
      "organization use",
      "profile",
      "project create",
      "project delete",
      "project list",
      "project show",
      "project update",
      "project-member add",
      "project-member list",
      "project-member remove",
      "project-member update",
      "report",
      "tag create",
      "tag delete",
      "tag list",
      "tag update",
      "task create",
      "task delete",
      "task list",
      "task update",
      "time-entry active",
      "time-entry aggregate",
      "time-entry bulk-delete",
      "time-entry bulk-update",
      "time-entry create",
      "time-entry delete",
      "time-entry list",
      "time-entry start",
      "time-entry stop",
      "time-entry update",
      "track cancel",
      "track list",
      "track show",
      "track start",
      "track stop",
      "upgrade",
      "where",
    ];
    expect(dashboard.schema.map(({ path }) => path.join(" ")).sort()).toEqual(expected.sort());
    const spec = (name: string) => dashboard.schema.find(({ path }) => path.join(" ") === name)!;
    expect(spec("login").fields).toContainEqual(
      expect.objectContaining({ name: "--token", required: true, secret: true }),
    );
    expect(spec("track cancel").fields.some(({ name }) => name === "--dry-run")).toBe(false);
    await dashboard.run("completion", { shell: "zsh" }, "#compdef solidtime");
    await dashboard.run("profile", { "--compact": true }, "smoke@example.com");
    await dashboard.run("discover context", {}, "Acme Ltd");
    await dashboard.run("upgrade", {}, "Upgraded to v999.0.0");
    expect(await fs.readFile(path.join(fixture.work, "npm-arguments"), "utf8")).toContain(
      "install\n-g\nhttps://github.com/VidGuiCode/solidtime-cli/releases/download/v999.0.0/",
    );
  });
}, 60000);

it("runs reports and filtered queries and verifies bulk changes in the mock state", async () => {
  await withDashboard(async (fixture) => {
    const dashboard = await actions(fixture);
    await dashboard.run("report", { "--json": true }, "human_seconds");
    await dashboard.run("time-entry aggregate", { "--group": "project", "--json": true });
    await dashboard.run("time-entry list", { "--member": MEMBER_ACME, "--json": true });
    const { entries } = await fixture.server.getState();
    const ids = entries
      .filter((entry) => entry.end)
      .slice(0, 2)
      .map((entry) => String(entry.id));
    expect(ids).toHaveLength(2);
    const values = { "--ids": ids.join(","), "--description": "Dummy bulk edit" };
    await dashboard.run(
      "time-entry bulk-update",
      { ...values, "--dry-run": true },
      '"dryRun": true',
    );
    expect(
      (await fixture.server.getState()).entries.filter(
        (entry) => entry.description === "Dummy bulk edit",
      ),
    ).toHaveLength(0);
    await dashboard.run("time-entry bulk-update", values);
    expect(
      (await fixture.server.getState()).entries.filter(
        (entry) => entry.description === "Dummy bulk edit",
      ),
    ).toHaveLength(2);
    await dashboard.run("time-entry bulk-delete", { "--ids": JSON.stringify(ids) });
    expect(
      (await fixture.server.getState()).entries.some((entry) => ids.includes(String(entry.id))),
    ).toBe(false);
  });
}, 70000);

it("groups dummy local timers by label and stops the requested group", async () => {
  await withDashboard(async (fixture) => {
    const dashboard = await actions(fixture);
    await dashboard.run("track start", { "--description": "Dummy group", "--label": "dummy" });
    await fixture.cli(["track", "start", "--description", "Dummy other", "--label", "other"]);
    await dashboard.run("track stop", { "--all": true, "--label": "dummy" });
    const tracks = JSON.parse((await fixture.cli(["track", "list", "--json"])).stdout) as {
      label: string;
    }[];
    expect(tracks.map(({ label }) => label)).toEqual(["other"]);
  });
}, 35000);

it("manages projects, tasks, customers and tags through the same forms", async () => {
  await withDashboard(async (fixture) => {
    const dashboard = await actions(fixture);
    const idFor = async (group: string, name: string) => {
      const result = await fixture.cli([group, "list", "--json"]);
      const items = JSON.parse(result.stdout) as { id: string; name: string }[];
      const item = items.find((candidate) => candidate.name === name);
      expect(item).toBeDefined();
      return item!.id;
    };
    for (const group of ["project", "client", "tag"]) {
      const name = `Dummy ${group}`;
      await dashboard.run(`${group} create`, { "--name": name });
      const id = await idFor(group, name);
      await dashboard.run(`${group} update`, { id, "--name": `${name} edited` });
      expect(await idFor(group, `${name} edited`)).toBe(id);
      await dashboard.run(`${group} delete`, { id });
      const { stdout } = await fixture.cli([group, "list", "--json"]);
      expect(stdout).not.toContain(id);
    }
    await dashboard.run("task update", { id: TASK_1, "--project": PROJ_A });
    const tasks = JSON.parse(
      (await fixture.cli(["task", "list", "--project", PROJ_A, "--json"])).stdout,
    ) as { id: string }[];
    expect(tasks.some((task) => task.id === TASK_1)).toBe(true);
    await dashboard.run("task delete", { id: TASK_1 });
    await dashboard.run("task delete", { id: TASK_1 }, "not found", "Action failed");
  });
}, 85000);

it("changes an isolated account, organization, member, project assignment and invitation", async () => {
  await withDashboard(async (fixture) => {
    const dashboard = await actions(fixture);
    await dashboard.run("organization update", { "--name": "Dummy organization edited" });
    expect(
      JSON.parse((await fixture.cli(["organization", "show", "--json"])).stdout),
    ).toMatchObject({ name: "Dummy organization edited" });
    await dashboard.run("member update", { id: MEMBER_ACME, "--role": "manager" });
    await dashboard.run("member list", { "--json": true }, "manager");
    await dashboard.run("project-member add", { "--project": PROJ_B, "--member": MEMBER_ACME });
    const assignments = JSON.parse(
      (await fixture.cli(["project-member", "list", "--project", PROJ_B, "--json"])).stdout,
    ) as { id: string }[];
    expect(assignments).toHaveLength(1);
    await dashboard.run("project-member update", {
      id: assignments[0].id,
      "--billable-rate": "1800",
    });
    await dashboard.run("project-member list", { "--project": PROJ_B, "--json": true }, "1800");
    await dashboard.run("project-member remove", { id: assignments[0].id });
    expect(
      JSON.parse(
        (await fixture.cli(["project-member", "list", "--project", PROJ_B, "--json"])).stdout,
      ),
    ).toEqual([]);
    await dashboard.run("invitation create", {
      "--email": "dummy@example.invalid",
      "--role": "employee",
    });
    const invites = JSON.parse((await fixture.cli(["invitation", "list", "--json"])).stdout) as {
      id: string;
    }[];
    expect(invites).toHaveLength(1);
    await dashboard.run("invitation resend", { id: invites[0].id });
    expect(
      (await fixture.server.getState()).requests.filter(
        ({ method, url }) =>
          method === "POST" && url.endsWith(`/invitations/${invites[0].id}/resend`),
      ),
    ).toHaveLength(1);
    await dashboard.run("invitation delete", { id: invites[0].id });
    expect(JSON.parse((await fixture.cli(["invitation", "list", "--json"])).stdout)).toEqual([]);
    const profiles = JSON.parse((await fixture.cli(["account", "list", "--json"])).stdout) as {
      name: string;
    }[];
    expect(profiles).toHaveLength(1);
    await dashboard.run("account remove", { account: profiles[0].name });
    // Login is available even when there is no saved profile.
    await dashboard.run(
      "login",
      { "--url": fixture.server.baseUrl, "--token": MOCK_TOKEN },
      "saved",
      "Result",
      "Sync issue",
    );
    await dashboard.run("logout");
    const config = JSON.parse(
      await fs.readFile(path.join(fixture.work, "config.json"), "utf8"),
    ) as { profiles: unknown[] };
    expect(config.profiles).toEqual([]);
  });
}, 100000);
