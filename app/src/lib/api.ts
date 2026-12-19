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

export type NixFlavor = "darwin" | "nixos" | "nix";

export interface NixSystemStatus {
  generation: number | null;
  count: number;
  /** e.g. `5.6 GiB` */
  size: string | null;
  /** Unix seconds */
  created: number | null;
}

export interface NixGeneration {
  number: number;
  date: string;
  current: boolean;
}

export interface NixProfilePackage {
  name: string;
  version: string | null;
  active: boolean;
}

export interface FlakeInput {
  name: string;
  source: string;
  /** Unix seconds */
  lastModified: number | null;
  rev: string | null;
}

export interface Flake {
  path: string;
  inputs: FlakeInput[];
}

export interface NixStatus {
  installed: boolean;
  version: string | null;
  flavor: NixFlavor;
  system: NixSystemStatus | null;
  generations: NixGeneration[];
  packages: NixProfilePackage[];
  flake: Flake | null;
}

export type NixAction = "collectGarbage" | "wipeGenerations";

export type Maintenance =
  | "brew-doctor"
  | "brew-cleanup"
  | "mise-prune"
  | "mise-cache-clear";

export interface MaintenanceInfo {
  action: Maintenance;
  backend: PackageBackend;
  label: string;
  description: string;
  command: string;
}

export type MaintenanceOutcome = "done" | "reported";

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
  nixStatus: () => invoke<NixStatus>("nix_status"),
  runNix: (action: NixAction, onEvent: (event: ApplyEvent) => void) => {
    const channel = new Channel<ApplyEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("run_nix", { action, onEvent: channel });
  },
  maintenance: (backend: PackageBackend) =>
    invoke<MaintenanceInfo[]>("maintenance", { backend }),
  runMaintenance: (action: Maintenance, onEvent: (event: ApplyEvent) => void) => {
    const channel = new Channel<ApplyEvent>();
    channel.onmessage = onEvent;
    return invoke<MaintenanceOutcome>("run_maintenance", { action, onEvent: channel });
  },
};

export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
