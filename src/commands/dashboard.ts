import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { constants } from "node:os";
import { fileURLToPath } from "node:url";
import { Command, Option } from "commander";
import { dashboardActions } from "./dashboard-actions.js";
import { exitWithError } from "../core/errors.js";

export function createDashboardCommand(program: Command): Command {
  return new Command("dashboard")
    .description("Open the Solidtime terminal dashboard")
    .option("--theme <name>", "Use a dashboard theme for this session")
    .addOption(new Option("--action-schema").hideHelp())
    .action(async ({ theme, actionSchema }: { theme?: string; actionSchema?: boolean }) => {
      if (actionSchema) {
        console.log(JSON.stringify(dashboardActions(program)));
        return;
      }
      // In a combined installation, the binary sits beside the bundled .backend.
      const backend = new URL("../../", import.meta.url);
      const executableName = process.platform === "win32" ? "solidtime-tui.exe" : "solidtime-tui";
      const bundled = fileURLToPath(new URL(`../${executableName}`, backend));
      const executable =
        backend.pathname.endsWith("/.backend/") && existsSync(bundled) ? bundled : executableName;
      const args = theme ? ["--theme", theme] : [];
      try {
        process.exitCode = await new Promise<number>((resolve, reject) => {
          const child = spawn(executable, args, { stdio: "inherit" });
          child.once("error", reject);
          child.once("close", (code, signal) =>
            resolve(code ?? (signal ? 128 + constants.signals[signal] : 1)),
          );
        });
      } catch (error) {
        const launchError = error as NodeJS.ErrnoException;
        exitWithError(
          launchError.code === "ENOENT"
            ? new Error("Dashboard unavailable. Install Solidtime TUI to enable this command.")
            : error,
        );
      }
    });
}
