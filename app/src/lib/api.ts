import { Channel, invoke } from "@tauri-apps/api/core";

export type Action = "ok" | "create" | "update" | "remove" | "conflict" | "blocked";
export type Resolution = "overwrite" | "adopt" | "skip";
export type Mode = "link" | "copy" | "template" | "generated";
export type Outcome = "applied" | "unchanged" | "skipped" | "failed";

export interface PlanItem {
  id: string;
  target: string;
  source: string | null;
  mode: Mode | null;
  profile: string | null;
  action: Action;
  reason: string | null;
  diff: string | null;
  canAdopt: boolean;
}

export type PackageKind = "tap" | "formula" | "cask" | "mas" | "mise";
export type PackageBackend = "brew" | "mas" | "mise";

export interface PackageItem {
  id: string;
  kind: PackageKind;
  name: string;
  displayName: string | null;
  version: string | null;
  profile: string | null;
  action: Action;
  reason: string | null;
}

export type MacosKind = "dock" | "dockSetting" | "defaultApp";

export interface MacosItem {
  id: string;
  kind: MacosKind;
  target: string;
  action: Action;
  reason: string | null;
  diff: string | null;
}

export interface Plan {
  items: PlanItem[];
  packages: PackageItem[];
  macos: MacosItem[];
}

export interface ApplyResult {
  id: string;
  target: string;
  outcome: Outcome;
  message: string | null;
}

export interface ApplyReport {
  results: ApplyResult[];
  backupDir: string | null;
}

/** What an apply is doing, streamed while it runs. */
export type ApplyEvent =
  | { type: "stage"; label: string; total: number }
  | { type: "step"; index: number; text: string; command: boolean }
  | { type: "output"; stderr: boolean; text: string };

export interface HostSummary {
  name: string;
  profiles: string[];
}

export interface Overview {
  repo: string;
  host: string;
  hosts: HostSummary[];
  profiles: string[];
  fileCount: number;
}

export interface MachineInfo {
  repo: string | null;
  host: string | null;
  hostname: string | null;
  configPath: string;
  version: string;
}

export interface RepoState {
  exists: boolean;
  hasConfig: boolean;
}

export const api = {
  machine: () => invoke<MachineInfo>("machine"),
  repoState: (path: string) => invoke<RepoState>("repo_state", { path }),
  cloneRepo: (url: string, dest: string) => invoke<string>("clone_repo", { url, dest }),
  listHosts: (repo: string) => invoke<HostSummary[]>("list_hosts", { repo }),
  setMachine: (repo: string, host: string) => invoke<void>("set_machine", { repo, host }),
  overview: () => invoke<Overview>("overview"),
  plan: () => invoke<Plan>("plan"),
  apply: (resolutions: Record<string, Resolution>, onEvent: (event: ApplyEvent) => void) => {
    const channel = new Channel<ApplyEvent>();
    channel.onmessage = onEvent;
    return invoke<ApplyReport>("apply", { resolutions, onEvent: channel });
  },
  applyPackages: (backend: PackageBackend, onEvent: (event: ApplyEvent) => void) => {
    const channel = new Channel<ApplyEvent>();
    channel.onmessage = onEvent;
    return invoke<ApplyReport>("apply_packages", { backend, onEvent: channel });
  },
};

export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
