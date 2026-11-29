import type { Command } from "commander";
import { SUPPORTED_SHELLS } from "../core/completion.js";

const readOnlyCommands = new Set(["where", "profile", "report", "completion", "discover"]);
const readOnlySubcommands = new Set(["list", "show", "active", "aggregate"]);
// Only advertise previews for actions that check the flag before writing.
const previews: Record<string, readonly string[]> = {
  account: ["use", "remove"],
  client: ["create", "update", "delete"],
  invitation: ["create", "resend", "delete"],
  login: [""],
  member: ["update"],
  organization: ["use", "update"],
  project: ["create", "update", "delete"],
  "project-member": ["add", "update", "remove"],
  tag: ["create", "update", "delete"],
  task: ["create", "update", "delete"],
  "time-entry": ["start", "stop", "create", "update", "delete", "bulk-update", "bulk-delete"],
  track: ["start", "stop"],
};
const contextCommands = new Set([
  "login",
  "logout",
  "account use",
  "account remove",
  "organization use",
]);

interface Field {
  name: string;
  help: string;
  kind: "argument" | "option" | "flag" | "global";
  required?: boolean;
  multiple?: boolean;
  secret?: boolean;
}

interface DashboardAction {
  path: string[];
  description: string;
  fields: Field[];
  effect: "read" | "write" | "context";
}

export function dashboardActions(program: Command): DashboardAction[] {
  function collect(command: Command, parent: string[]): DashboardAction[] {
    if ((command as Command & { _hidden?: boolean })._hidden || command.name() === "dashboard") {
      return [];
    }
    const path = [...parent, command.name()];
    if (command.commands.length) {
      return command.commands.flatMap((child) => collect(child, path));
    }

    const name = path.join(" ");
    const readOnly = readOnlyCommands.has(path[0]) || readOnlySubcommands.has(command.name());
    const effect = readOnly ? "read" : contextCommands.has(name) ? "context" : "write";
    const fields: Field[] = command.registeredArguments.map((arg) => ({
      name: arg.name(),
      help: name === "completion" ? SUPPORTED_SHELLS.join(", ") : arg.description,
      kind: "argument",
      required: arg.required,
      multiple: arg.variadic,
    }));
    for (const opt of command.options) {
      if (opt.hidden || !opt.long) continue;
      fields.push({
        name: opt.long,
        help: opt.description,
        kind: opt.required || opt.optional ? "option" : "flag",
        required: opt.mandatory || (name === "login" && ["--url", "--token"].includes(opt.long)),
        multiple: opt.variadic,
        secret: opt.long === "--token",
      });
    }
    if (fields.some((field) => field.name === "--json")) {
      fields.push({ name: "--compact", help: "Compact JSON output", kind: "global" });
    }
    if (previews[path[0]]?.includes(path[1] ?? "")) {
      fields.push({
        name: "--dry-run",
        help: "Preview the change without saving it",
        kind: "global",
      });
    }
    const description =
      name === "upgrade" ? "Check for and install a global npm CLI update" : command.description();
    return [{ path, description, fields, effect }];
  }

  return program.commands.flatMap((command) => collect(command, []));
}
