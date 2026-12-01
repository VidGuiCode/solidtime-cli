import type { Command } from "commander";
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
export declare function dashboardActions(program: Command): DashboardAction[];
export {};
//# sourceMappingURL=dashboard-actions.d.ts.map