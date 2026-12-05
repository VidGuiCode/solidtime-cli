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
  TASK_2,
} from "../../tests/integration/mock-server.js";

const run = promisify(execFile);
const terminalDriver = fileURLToPath(new URL("timer-terminal.py", import.meta.url));
const windows = process.platform === "win32";
type RunText = Promise<{ stdout: string; stderr: string }>;
type Step = { expect: string } | { absent: string } | { send: string };
type TerminalSize = { rows: number; columns: number };

async function withDashboard(
  scenario: (fixture: {
    cli: (args: string[]) => RunText;
    terminal: (steps: Step[], size?: TerminalSize) => RunText;
    server: MockSolidtimeServer;
    tracks: string;
    work: string;
  }) => Promise<void>,
) {
  const binary = process.env.SOLIDTIME_TUI_TEST_BIN;
  if (!binary) throw new Error("Set SOLIDTIME_TUI_TEST_BIN to the staged TUI executable.");
  const solidtime = path.join(path.dirname(binary), "solidtime");
  const [cliProgram, ...cliPrefix] = windows
    ? [process.execPath, path.join(path.dirname(binary), ".backend", "dist", "cli.js")]
    : [solidtime];
  const server = new MockSolidtimeServer();
  const work = await fs.mkdtemp(path.join(os.tmpdir(), "solidtime-tui-test-"));
  const tracks = path.join(work, "tracks");
  try {
    await server.start();
    const env = { ...process.env };
    for (const key of Object.keys(env)) {
      if (key.toUpperCase().startsWith("SOLIDTIME_")) delete env[key];
    }
    const pathKey = Object.keys(env).find((key) => key.toUpperCase() === "PATH") ?? "PATH";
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
      path.join(work, windows ? "npm.cmd" : "npm"),
      windows
        ? '@echo off\r\n>"%HOME%\\npm-arguments" echo %*\r\n'
        : '#!/bin/sh\nprintf \'%s\\n\' "$@" > "$HOME/npm-arguments"\n',
      { mode: 0o755 },
    );
    Object.assign(env, {
      HOME: work,
      ...(windows ? { USERPROFILE: work, APPDATA: work, LOCALAPPDATA: work } : {}),
      TERM: "xterm-256color",
      PYTHONIOENCODING: "utf-8",
      NODE_OPTIONS: `--import=${pathToFileURL(fetchGuard).href}`,
      [pathKey]: [work, path.dirname(process.execPath), env[pathKey] ?? ""].join(path.delimiter),
      XDG_CONFIG_HOME: work,
      SOLIDTIME_CONFIG: path.join(work, "config.json"),
      SOLIDTIME_TRACK_DIR: tracks,
    });

    const cli = (args: string[]) =>
      run(cliProgram, [...cliPrefix, "--no-interactive", ...args], {
        env,
        timeout: 10000,
        encoding: "utf8",
      });
    const terminal = (steps: Step[], size?: TerminalSize) =>
      run(
        windows ? "python" : "python3",
        [terminalDriver, JSON.stringify(steps), cliProgram, ...cliPrefix, "dashboard"],
        {
          env: size ? { ...env, SOLIDTIME_TUI_TEST_SIZE: `${size.rows}x${size.columns}` } : env,
          timeout: 30000,
          encoding: "utf8",
        },
      );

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
      { absent: "Discard local timer?" },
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

async function createBooking(
  cli: Fixture["cli"],
  description: string,
  day: number,
  project: string,
  task?: string,
) {
  const date = `2026-01-${String(day).padStart(2, "0")}`;
  const { stdout } = await cli([
    "te",
    "create",
    "--description",
    description,
    "--project",
    project,
    "--start",
    `${date}T10:00:00Z`,
    "--end",
    `${date}T11:00:00Z`,
    "--json",
    ...(task ? ["--task", task] : []),
  ]);
  return (JSON.parse(stdout) as { id: string }).id;
}

it("reviews named History selections, then edits and deletes only those entries", async () => {
  await withDashboard(async ({ cli, terminal, server }) => {
    const first = await createBooking(cli, "Batch sample alpha", 15, PROJ_A);
    const second = await createBooking(cli, "Batch sample beta", 16, PROJ_B);
    const untouched = await createBooking(cli, "Untouched booking", 17, PROJ_B);
    await terminal([
      { expect: "Synced" },
      { send: "/" },
      { expect: "Enter a description to search." },
      { send: "Batch sample\r" },
      { expect: "2 loaded" },
      { send: " \x1b[B " },
      { expect: "2 marked" },
      { send: "b" },
      { expect: "Edit selected entries" },
      { expect: "Enter Run" },
      { send: "Batch sample updated\r" },
      { expect: "2 selected · 02:00:00 total" },
      { expect: "Batch sample alpha" },
      { expect: "Batch sample beta" },
      { send: "\x1b" },
      { expect: "Enter Run" },
      { send: "\r" },
      { expect: "Apply these changes to the selected entries?" },
      { send: "\r" },
      { expect: "Updated: 2 entries" },
      { send: "\x1b" },
      { expect: "Enter Run" },
      { send: "\x1b" },
      { expect: "2 loaded" },
      { send: " \x1b[B " },
      { expect: "2 marked" },
      { send: "d" },
      { expect: "Permanently delete the selected entries?" },
      { expect: "2 selected · 02:00:00 total" },
      { send: "\r" },
      { expect: "Deleted: 2 entries" },
      { send: "\x1b" },
      { expect: "Enter Run" },
      { send: "\x1b" },
      { expect: "No matching completed entries." },
      { send: "\x1b" },
      { expect: "Running timers" },
      { send: "q" },
    ]);
    const { entries, requests } = await server.getState();
    expect(entries.map((entry) => entry.id)).toContain(untouched);
    expect(entries.map((entry) => entry.id)).not.toContain(first);
    expect(entries.map((entry) => entry.id)).not.toContain(second);
    expect(
      requests.filter(
        (request) => request.method === "PATCH" && request.url.endsWith("/time-entries"),
      ),
    ).toHaveLength(1);
    expect(
      requests.filter(
        (request) => request.method === "DELETE" && request.url.endsWith("/time-entries"),
      ),
    ).toHaveLength(1);
  });
}, 40000);

it("separates timer controls from navigation and opens views from the dashboard menu", async () => {
  await withDashboard(async ({ cli, terminal }) => {
    await cli(["track", "start", "--description", "Dummy menu timer"]);
    await terminal([
      { expect: "Synced" },
      { expect: "N New timer" },
      { expect: "S Stop" },
      { expect: "B Log time" },
      { expect: ": Actions  ? Menu  Q Quit" },
      { absent: "G Activity" },
      { send: "?" },
      { expect: "› History" },
      { send: "\x1b[B\x1b[B\x1b[B" },
      { expect: "› Reports" },
      { send: "\r" },
      { expect: "All dates · Grouped by Project" },
      { send: "\x1b" },
      { absent: "All dates · Grouped by Project" },
      { send: "\t" },
      { expect: "Enter Details" },
      { absent: "S Stop" },
      { send: "?" },
      { expect: "› History" },
      { send: "\x1b[C" },
      { expect: "Delete entry" },
      { absent: "Discard local timer" },
      { send: "\t" },
      { expect: "› Projects" },
      { expect: "Command actions" },
      { send: "?" },
      { absent: "› Projects" },
      { send: "q" },
    ]);
  });
}, 35000);

it("keeps the timer controls and menu usable at the minimum terminal size", async () => {
  await withDashboard(async ({ cli, terminal, server }) => {
    await cli(["track", "start", "--description", "Dummy compact timer"]);
    await terminal(
      [
        { expect: "Synced" },
        { expect: "N New timer" },
        { expect: "S Stop" },
        { expect: "? Menu  Q Quit" },
        { absent: ": Actions" },
        { expect: "Running timers" },
        { send: "\x04" },
        { absent: "Running timers" },
        { send: "\x15" },
        { expect: "Running timers" },
        { send: "?" },
        { expect: "› History" },
        { send: "\x1b[B\x1b[B\x1b[B\x1b[B\x1b[B" },
        { expect: "› Team activity" },
        { send: "\t" },
        { expect: "› New timer" },
        { send: "\x1b[B\x1b[B" },
        { expect: "› Stop timer" },
        { send: "\r" },
        { expect: "Stop timer" },
        { absent: "› Stop timer" },
        { send: "\x1b" },
        { absent: "Stop timer" },
        { send: "q" },
      ],
      { rows: 12, columns: 37 },
    );
    const { requests } = await server.getState();
    expect(requests.filter(({ method }) => method === "POST")).toEqual([]);
  });
}, 35000);

it("shows the current week's project breakdown in the dashboard and My week", async () => {
  await withDashboard(async ({ cli, terminal }) => {
    const start = new Date();
    start.setDate(start.getDate() - ((start.getDay() + 6) % 7));
    start.setHours(8, 0, 0, 0);
    for (const [description, minutes, project] of [
      ["Weekly project entry", 90, PROJ_B],
      ["Weekly unassigned entry", 30, null],
    ] as const) {
      await cli([
        "te",
        "create",
        "--description",
        description,
        "--start",
        start.toISOString(),
        "--end",
        new Date(start.getTime() + minutes * 60_000).toISOString(),
        ...(project ? ["--project", project] : []),
      ]);
    }
    await terminal(
      [
        { expect: "This week" },
        { expect: "Spent time  02:00:00" },
        { expect: "No project" },
        { send: "w" },
        { expect: "Spent time 02:00:00" },
        { expect: "By project" },
        { expect: "Website Redesign" },
        { expect: "No project" },
        { send: "\x1b" },
        { send: "q" },
      ],
      { rows: 33, columns: 84 },
    );
    await terminal(
      [
        { expect: "Synced" },
        { send: "\x04" },
        { expect: "This week" },
        { expect: "Spent time  02:00:00" },
        { expect: "No project" },
        { send: "q" },
      ],
      { rows: 26, columns: 37 },
    );
  });
}, 35000);

it("keeps the date and group filters when a report row opens History", async () => {
  await withDashboard(async ({ cli, terminal, server }) => {
    await createBooking(cli, "Report drilldown in period", 15, PROJ_B, TASK_1);
    await createBooking(cli, "Report booking outside period", 14, PROJ_B, TASK_1);
    await terminal([
      { expect: "Synced" },
      { send: "v" },
      { expect: "Grouped by Project" },
      { expect: "› Website Redesign" },
      { send: "f" },
      { expect: "YYYY-MM-DD" },
      { send: "2026-01-15\t2026-01-15\r" },
      { expect: "2026-01-15 through 2026-01-15" },
      { expect: "› Website Redesign" },
      { send: "\r" },
      { expect: "Report drilldown in period" },
      { expect: "1 loaded" },
      { send: "\x1b" },
      { expect: "Grouped by Project" },
      { send: "g" },
      { expect: "Grouped by Task" },
      { expect: "› Design" },
      { send: "\r" },
      { expect: "Report drilldown in period" },
      { expect: "1 loaded" },
      { send: "\x1b" },
      { expect: "Grouped by Task" },
      { send: "\x1b" },
      { expect: "Running timers" },
      { send: "q" },
    ]);
    const { requests } = await server.getState();
    const paths = requests.map(({ url }) => new URL(url, "http://127.0.0.1"));
    const report = paths.find(
      (url) =>
        url.pathname.endsWith("/time-entries/aggregate") &&
        url.searchParams.get("group") === "task",
    );
    const project = paths.find(
      (url) =>
        url.searchParams.get("project_ids[]") === PROJ_B && url.searchParams.get("limit") === "50",
    );
    const task = paths.find(
      (url) =>
        url.searchParams.get("task_ids[]") === TASK_1 && url.searchParams.get("limit") === "50",
    );
    expect(report).toBeDefined();
    expect(project).toBeDefined();
    expect(task).toBeDefined();
    for (const key of ["start", "end"]) {
      expect(project?.searchParams.get(key)).toBe(report?.searchParams.get(key));
      expect(task?.searchParams.get(key)).toBe(report?.searchParams.get(key));
    }
    expect(project?.searchParams.has("member_id")).toBe(false);
  });
}, 40000);

it("moves the selected project task using a named destination picker", async () => {
  await withDashboard(async ({ cli, terminal }) => {
    await terminal([
      { expect: "Synced" },
      { send: "p" },
      { expect: "› ● Client & Sons" },
      { send: "\x1b[B\r" },
      { expect: "Project & tasks" },
      { expect: "Implement feature X" },
      { send: "m" },
      { expect: "Manage Website Redesign" },
      { expect: "Move selected task" },
      { send: "Move selected task\r" },
      { expect: "Task · Design" },
      { expect: "F2 Choose by name" },
      { send: "\x1bOQ" },
      { expect: "Choose projects" },
      { expect: "Client & Sons" },
      { send: "Client & Sons\r" },
      { expect: "Enter Run" },
      { expect: "Client & Sons" },
      { send: "\r" },
      { expect: "Run this action and apply changes?" },
      { send: "\r" },
      { expect: "Updated task:" },
      { send: "\x1b" },
      { expect: "Enter Run" },
      { send: "\x1b" },
      { expect: "Manage Website Redesign" },
      { send: "\x1b" },
      { expect: "Project & tasks" },
      { expect: "› Implement feature X" },
      { send: "\x1b" },
      { expect: "Select a project to view its tasks" },
      { send: "\x1b" },
      { expect: "Running timers" },
      { send: "q" },
    ]);
    const tasks = JSON.parse(
      (await cli(["task", "list", "--project", PROJ_A, "--json"])).stdout,
    ) as { id: string }[];
    expect(tasks.some(({ id }) => id === TASK_1)).toBe(true);
  });
}, 40000);

it("manages memberships and invitations from their project and account screens", async () => {
  await withDashboard(async ({ cli, terminal }) => {
    await terminal([
      { expect: "Synced" },
      { send: "p" },
      { expect: "› ● Client & Sons" },
      { send: "\x1b[Bm" },
      { expect: "Manage Website Redesign" },
      { expect: "Add project member" },
      { send: "Add project member\r" },
      { expect: "F2 Choose by name" },
      { send: "\x1bOQ" },
      { expect: "Choose members" },
      { expect: "Smoke Tester" },
      { send: "Smoke Tester\r" },
      { expect: "Enter Run" },
      { expect: "Smoke Tester" },
      { send: "\r" },
      { expect: "Run this action and apply changes?" },
      { send: "\r" },
      { expect: "Added member" },
      { send: "\x1b" },
      { expect: "Enter Run" },
      { send: "\x1b" },
      { expect: "Manage Website Redesign" },
      { send: "\x1b" },
      { expect: "Select a project to view its tasks" },
      { send: "\x1b" },
      { expect: "Running timers" },
      { send: "q" },
    ]);
    const assignments = JSON.parse(
      (await cli(["project-member", "list", "--project", PROJ_B, "--json"])).stdout,
    ) as { member_id: string }[];
    expect(assignments).toEqual([expect.objectContaining({ member_id: MEMBER_ACME })]);

    await terminal([
      { expect: "Synced" },
      { expect: "7-day total" },
      { expect: "Smoke Test" },
      { send: "a" },
      { expect: "Account & organizations" },
      { expect: "M Manage" },
      { send: "m" },
      { expect: "Manage Acme Ltd" },
      { expect: "Edit organization settings" },
      { send: "Send invitation\r" },
      { expect: "Enter Run" },
      { send: "context@example.invalid\temployee\r" },
      { expect: "Run this action and apply changes?" },
      { send: "\r" },
      { expect: "Invited: context@example.invalid" },
      { send: "\x1b" },
      { expect: "Enter Run" },
      { send: "\x1b" },
      { expect: "Manage Acme Ltd" },
      { send: "\x1b" },
      { expect: "Account & organizations" },
      { expect: "M Manage" },
      { send: "\x1b" },
      { absent: "Account & organizations" },
      { send: "q" },
    ]);
    const invitations = JSON.parse((await cli(["invitation", "list", "--json"])).stdout) as {
      email: string;
    }[];
    expect(invitations).toEqual([expect.objectContaining({ email: "context@example.invalid" })]);
  });
}, 60000);

it("filters entries using named members and multiple named tasks", async () => {
  await withDashboard(async ({ terminal, server }) => {
    await terminal([
      { expect: "Synced" },
      { send: ":" },
      { expect: "account list" },
      { send: "time-entry list\r" },
      { expect: "Enter Run" },
      { send: "\t\x1bOQ" },
      { expect: "Choose members" },
      { expect: "› Smoke Tester" },
      { send: "\r" },
      { expect: "F2 Choose by name" },
      { expect: "Smoke Tester" },
      { send: "\t\t\t\t\t\x1bOQ" },
      { expect: "Choose tasks" },
      { expect: "› Code review" },
      { send: "Design" },
      { expect: "› Design" },
      { send: "\t" },
      { expect: "◆ Design" },
      { send: "\x7f\x7f\x7f\x7f\x7f\x7fImplement" },
      { expect: "› Implement feature X" },
      { send: "\t" },
      { expect: "◆ Implement feature X" },
      { send: "\r" },
      { expect: "Enter Run" },
      { expect: "Design, Implement feature X" },
      { send: "\r" },
      { expect: "Result · time-entry list" },
      { send: "\x1b" },
      { expect: "Enter Run" },
      { send: "\x1b" },
      { expect: "Find" },
      { send: "\x1b" },
      { expect: "Running timers" },
      { send: "q" },
    ]);
    const { requests } = await server.getState();
    const search = requests
      .map(({ url }) => new URL(url, "http://127.0.0.1"))
      .find(
        (url) =>
          url.searchParams.get("member_id") === MEMBER_ACME &&
          url.searchParams.getAll("task_ids[]").length === 2,
      );
    expect(search?.searchParams.getAll("task_ids[]")).toContain(TASK_1);
  });
}, 40000);

it("refreshes a dated report after a deletion in its History drilldown", async () => {
  await withDashboard(async ({ cli, terminal, server }) => {
    const id = await createBooking(cli, "Report stale total fixture", 15, PROJ_B);
    await terminal([
      { expect: "Synced" },
      { send: "v" },
      { expect: "› Website Redesign" },
      { send: "f" },
      { expect: "YYYY-MM-DD" },
      { send: "2026-01-15\t2026-01-15\r" },
      { expect: "2026-01-15 through 2026-01-15" },
      { expect: "Total · 01:00:00" },
      { send: "\r" },
      { expect: "Report stale total fixture" },
      { expect: "1 loaded" },
      { send: "d" },
      { expect: "Delete time entry?" },
      { send: "\r" },
      { expect: "No matching completed entries." },
      { send: "\x1b" },
      { expect: "2026-01-15 through 2026-01-15" },
      { expect: "No time entries in this period." },
      { send: "\x1b" },
      { absent: "Reports" },
      { send: "q" },
    ]);
    const { entries, requests } = await server.getState();
    expect(entries.some((entry) => entry.id === id)).toBe(false);
    const reportCalls = requests
      .map(({ url }) => new URL(url, "http://127.0.0.1"))
      .filter(
        (url) =>
          url.pathname.endsWith("/time-entries") &&
          url.searchParams.has("start") &&
          !url.searchParams.has("project_ids[]") &&
          !url.searchParams.has("member_id"),
      );
    expect(reportCalls).toHaveLength(2);
  });
}, 40000);

it("preserves a manually entered task name when adding another via F2", async () => {
  await withDashboard(async ({ terminal, server }) => {
    await terminal([
      { expect: "Synced" },
      { send: ":" },
      { expect: "account list" },
      { send: "time-entry list\r" },
      { expect: "Enter Run" },
      { send: "\t\t\t\t\t\tDesign\x1bOQ" },
      { expect: "Choose tasks" },
      { expect: "› Code review" },
      { send: "Implement" },
      { expect: "› Implement feature X" },
      { send: "\t" },
      { expect: "◆ Implement feature X" },
      { send: "\r" },
      { expect: "Enter Run" },
      { expect: "Implement feature X" },
      { send: "\r" },
      { expect: "Result · time-entry list" },
      { send: "\x1b" },
      { expect: "Enter Run" },
      { send: "\x1b" },
      { expect: "Find" },
      { send: "\x1b" },
      { absent: "Enter Open" },
      { send: "q" },
    ]);
    const { requests } = await server.getState();
    const query = requests
      .map(({ url }) => new URL(url, "http://127.0.0.1"))
      .find((url) => url.searchParams.getAll("task_ids[]").length > 0);
    expect(query?.searchParams.getAll("task_ids[]")).toEqual([TASK_1, TASK_2]);
  });
}, 40000);

it("clears an optional multi-value filter after explicitly unmarking its last task", async () => {
  await withDashboard(async ({ terminal, server }) => {
    await terminal([
      { expect: "Synced" },
      { send: ":" },
      { expect: "account list" },
      { send: "time-entry list\r" },
      { expect: "Enter Run" },
      { send: "\t\t\t\t\t\t\x1bOQ" },
      { expect: "Choose tasks" },
      { expect: "› Code review" },
      { send: "Design" },
      { expect: "› Design" },
      { send: "\t" },
      { expect: "◆ Design" },
      { send: "\r" },
      { expect: "Enter Run" },
      { expect: "Design" },
      { send: "\x1bOQ" },
      { expect: "Choose tasks" },
      { expect: "✓ Design" },
      { send: "Design" },
      { expect: "◆ Design" },
      { send: "\t" },
      { expect: "› Design" },
      { send: "\r" },
      { expect: "Enter Run" },
      { send: "\r" },
      { expect: "Result · time-entry list" },
      { send: "\x1b" },
      { expect: "Enter Run" },
      { send: "\x1b" },
      { expect: "Find" },
      { send: "\x1b" },
      { absent: "Enter Open" },
      { send: "q" },
    ]);
    const { requests } = await server.getState();
    const listing = requests
      .map(({ url }) => new URL(url, "http://127.0.0.1"))
      .find(
        (url) =>
          url.pathname.endsWith("/time-entries") &&
          url.searchParams.get("limit") === "50" &&
          !url.searchParams.has("member_id"),
      );
    expect(listing).toBeDefined();
    expect(listing?.searchParams.getAll("task_ids[]")).toEqual([]);
  });
}, 40000);

it("limits the task picker to the selected project's tasks", async () => {
  await withDashboard(async ({ terminal }) => {
    await terminal([
      { expect: "Synced" },
      { send: ":" },
      { expect: "account list" },
      { send: "time-entry list\r" },
      { expect: "Enter Run" },
      { send: "\t\t\tWebsite Redesign\t\t\t\x1bOQ" },
      { expect: "Choose tasks" },
      { expect: "› Design" },
      { absent: "Code review" },
      { expect: "Implement feature X" },
      { send: "\x1b" },
      { absent: "Choose tasks" },
      { expect: "Enter Run" },
      { send: "\x1b" },
      { expect: "Enter Open" },
      { send: "\x1b" },
      { absent: "Enter Open" },
      { send: "q" },
    ]);
  });
}, 40000);
