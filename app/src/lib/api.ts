import { Channel, invoke, isTauri } from "@tauri-apps/api/core";

export type Action = "ok" | "create" | "update" | "remove" | "conflict" | "blocked";
export type Resolution = "overwrite" | "adopt" | "skip";
export type Mode = "link" | "copy" | "template" | "generated" | "merge";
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
  /** A newer version available upstream, when the backend reports one. */
  latest: string | null;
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

export type ProviderApi = "openai" | "openai-responses" | "anthropic" | "google";

export interface Provider {
  /** Display name; defaults to the provider id. */
  name?: string;
  api: ProviderApi;
  baseUrl: string;
  /** Secret ref (`dotenv://`, `keychain://`, `op://`), never a literal key. */
  apiKey?: string;
}

export interface CatalogModel {
  id: string;
  name: string;
}

/** One provider from the models.dev catalog. */
export interface CatalogProvider {
  id: string;
  name: string;
  /** Wire API loadout writes; null when models.dev's SDK is unsupported. */
  api: ProviderApi | null;
  baseUrl: string | null;
  /** Env vars that hold the key; the first names the suggested `dotenv://~/.env#NAME` ref. */
  env: string[];
  doc: string | null;
  models: CatalogModel[];
}

export interface ModelsCatalog {
  providers: CatalogProvider[];
}

export interface HarnessProvider {
  /** Model name written to the harness config; optional. */
  model?: string;
}

export interface Harness {
  /** Where the harness reads skills from; empty for the built-in default. */
  skillsDir?: string;
  /** Provider id → model selection; each id names a provider in `agents.providers`. */
  providers?: Record<string, HarnessProvider>;
  /** Id in `providers` the harness uses by default. */
  default?: string;
}

export interface Skills {
  /** Repo-relative source directory; empty for `agents/skills`. */
  source?: string;
  include?: string[];
  exclude?: string[];
}

export interface Agents {
  harnesses?: Record<string, Harness>;
  providers?: Record<string, Provider>;
  skills?: Skills;
}

export interface SkillInfo {
  name: string;
  description: string | null;
}

export interface ProfileAgents {
  profile: string;
  agents: Agents;
}

export interface KnownHarness {
  id: string;
  label: string;
  defaultSkillsDir: string;
  /** Config file provider settings are merged into; null when unsupported. */
  providerConfig: string | null;
  providerApis: ProviderApi[];
  /** Whether the harness config can hold more than one provider at once. */
  multiProvider: boolean;
}

export type HarnessEntryState = "managed" | "conflict" | "unmanaged";

export interface HarnessEntry {
  name: string;
  /** What sits on disk, e.g. "directory" or "symlink to ~/.skills-manager/…". */
  kind: string;
  state: HarnessEntryState;
}

export interface ExistingProvider {
  id: string;
  baseUrl: string | null;
  models: string[];
  isDefault: boolean;
  state: HarnessEntryState;
}

export interface ActiveHarness {
  id: string;
  label: string;
  skillsDir: string;
  providers: Record<string, HarnessProvider>;
  default: string | null;
  existingProviders: ExistingProvider[];
  entries: HarnessEntry[];
}

export interface LockedSkill {
  name: string;
  source: string;
  ref: string;
  path: string;
  commit: string | null;
  exclude: string[];
  /** Whether the skill directory exists in the repo's skills source. */
  present: boolean;
  /** Whether the skill directory has uncommitted changes in git. */
  dirty: boolean;
}

export type SkillCheckState = "up-to-date" | "update-available" | "unpinned" | "error";

export interface SkillUpdateStatus {
  name: string;
  source: string;
  ref: string;
  path: string;
  pinned: string | null;
  latest: string | null;
  state: SkillCheckState;
  error: string | null;
}

export type SkillUpdateState = "updated" | "up-to-date" | "error";

export interface SkillUpdateOutcome {
  name: string;
  previous: string | null;
  commit: string | null;
  state: SkillUpdateState;
  error: string | null;
}

export interface SkillUpdateReport {
  outcomes: SkillUpdateOutcome[];
}

export interface AgentsInfo {
  host: string;
  profiles: ProfileAgents[];
  knownHarnesses: KnownHarness[];
  source: string;
  skills: SkillInfo[];
  providers: Record<string, Provider>;
  activeHarnesses: ActiveHarness[];
  blocked: string | null;
  skillSources: LockedSkill[];
}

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

export type ClosureChangeKind = "added" | "removed" | "changed";

export interface ClosureChange {
  name: string;
  from: string | null;
  to: string | null;
  kind: ClosureChangeKind;
  sizeDelta: string | null;
}

export interface NixSwitchPlan {
  flavor: NixFlavor;
  host: string;
  flake: string;
  current: string | null;
  target: string;
  upToDate: boolean;
  currentGeneration: number | null;
  nextGeneration: number | null;
  sizeBefore: string | null;
  sizeAfter: string | null;
  changes: ClosureChange[];
  warnings: string[];
  fingerprint: string;
  command: string;
}

export type NixAction = "collectGarbage" | "wipeGenerations" | "updateFlake";

export type Maintenance =
  | "brew-update"
  | "brew-upgrade"
  | "brew-doctor"
  | "brew-cleanup"
  | "mise-update"
  | "mise-prune"
  | "mise-cache-clear"
  | "mas-upgrade";

export interface MaintenanceInfo {
  action: Maintenance;
  backend: PackageBackend;
  label: string;
  description: string;
  command: string;
}

export type MaintenanceOutcome = "done" | "reported";

/** True in the desktop window; false in a browser served by the web UI. */
export const inTauri = isTauri();

/** What the web UI's server asks for before it shows the app. */
export interface Session {
  /** Whether the server has a password. */
  password: boolean;
  authenticated: boolean;
}

export interface WebStatus {
  enabled: boolean;
  port: number;
  hasPassword: boolean;
  running: boolean;
  url: string | null;
}

// --- talking to loadout -----------------------------------------------------

/**
 * The desktop app answers through Tauri's IPC; a browser answers through the
 * HTTP API the app serves, which offers the same calls.
 */
const TOKEN_KEY = "loadout.ui.token";

let token: string | null = readToken();
let signedOut: (() => void) | null = null;

/** Called when the server rejects the session, so the app can ask again. */
export function onSignedOut(handler: () => void) {
  signedOut = handler;
}

function readToken(): string | null {
  try {
    return localStorage.getItem(TOKEN_KEY);
  } catch {
    return null;
  }
}

function storeToken(value: string | null) {
  token = value;
  try {
    if (value) localStorage.setItem(TOKEN_KEY, value);
    else localStorage.removeItem(TOKEN_KEY);
  } catch {
    // Only in memory then; a reload asks for the password again.
  }
}

function headers(): Record<string, string> {
  const out: Record<string, string> = { "Content-Type": "application/json", "X-Loadout-UI": "1" };
  if (token) out.Authorization = `Bearer ${token}`;
  return out;
}

function serverError(text: string): string | null {
  try {
    const body = JSON.parse(text);
    if (typeof body.error === "string") return body.error;
  } catch {
    // Not JSON, so something in front of the server answered.
  }
  return null;
}

async function failure(response: Response): Promise<Error> {
  if (response.status === 401) {
    storeToken(null);
    signedOut?.();
    return new Error("Signed out. Enter the web UI password again.");
  }
  const text = await response.text().catch(() => "");
  const error = serverError(text);
  if (error) return new Error(error);
  if ([500, 502, 503, 504].includes(response.status)) {
    return new Error("The loadout web UI is not running. Turn it on in Loadout → Settings → Web UI.");
  }
  return new Error(text || `loadout: request failed (${response.status})`);
}

async function post(name: string, args: unknown): Promise<Response> {
  try {
    return await fetch(`/api/${name}`, {
      method: "POST",
      headers: headers(),
      body: JSON.stringify(args ?? {}),
    });
  } catch {
    throw new Error("Could not reach the loadout web UI. Is it turned on in Settings?");
  }
}

async function request<T>(name: string, args?: unknown): Promise<T> {
  const response = await post(name, args);
  if (!response.ok) throw await failure(response);
  return (await response.json()) as T;
}

/**
 * Reads the server-sent events an apply streams: one frame per event, then
 * one carrying the result or the error.
 */
async function stream<T>(
  name: string,
  args: unknown,
  onEvent: (event: ApplyEvent) => void,
): Promise<T> {
  const response = await post(name, args);
  if (!response.ok) throw await failure(response);
  const body = response.body;
  if (!body) throw new Error("loadout: the browser returned no response body");

  const reader = body.getReader();
  const decoder = new TextDecoder();
  let pending = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    pending += decoder.decode(value, { stream: true });
    for (let cut = pending.indexOf("\n\n"); cut >= 0; cut = pending.indexOf("\n\n")) {
      const data = pending
        .slice(0, cut)
        .split("\n")
        .filter((line) => line.startsWith("data: "))
        .map((line) => line.slice(6))
        .join("\n");
      pending = pending.slice(cut + 2);
      if (!data) continue;
      const message = JSON.parse(data) as { event?: ApplyEvent; result?: T; error?: string };
      if (message.error) throw new Error(message.error);
      if (message.event) onEvent(message.event);
      if ("result" in message) return message.result as T;
    }
  }
  throw new Error("loadout: the response ended before the result");
}

function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return inTauri ? invoke<T>(command, args) : request<T>(command, args);
}

function callStream<T>(
  command: string,
  args: Record<string, unknown>,
  onEvent: (event: ApplyEvent) => void,
): Promise<T> {
  if (!inTauri) return stream<T>(command, args, onEvent);
  const channel = new Channel<ApplyEvent>();
  channel.onmessage = onEvent;
  return invoke<T>(command, { ...args, onEvent: channel });
}

// --- the calls both shells make ---------------------------------------------

export const api = {
  machine: () => call<MachineInfo>("machine"),
  repoState: (path: string) => call<RepoState>("repo_state", { path }),
  cloneRepo: (url: string, dest: string) => call<string>("clone_repo", { url, dest }),
  listHosts: (repo: string) => call<HostSummary[]>("list_hosts", { repo }),
  setMachine: (repo: string, host: string) => call<void>("set_machine", { repo, host }),
  overview: () => call<Overview>("overview"),
  plan: () => call<Plan>("plan"),
  agentsInfo: () => call<AgentsInfo>("agents_info"),
  saveAgents: (profile: string, agents: Agents) => call<void>("save_agents", { profile, agents }),
  skillsCheck: () => call<SkillUpdateStatus[]>("skills_check"),
  skillsUpdate: (names: string[], force = false) =>
    call<SkillUpdateReport>("skills_update", { names, force }),
  /** Providers and models from models.dev, cached; `refresh` fetches a new snapshot. */
  models: (refresh = false) => call<ModelsCatalog>("models", { refresh }),
  apply: (resolutions: Record<string, Resolution>, onEvent: (event: ApplyEvent) => void) =>
    callStream<ApplyReport>("apply", { resolutions }, onEvent),
  applyPackages: (backend: PackageBackend, onEvent: (event: ApplyEvent) => void) =>
    callStream<ApplyReport>("apply_packages", { backend }, onEvent),
  nixStatus: () => call<NixStatus>("nix_status"),
  runNix: (action: NixAction, onEvent: (event: ApplyEvent) => void) =>
    callStream<void>("run_nix", { action }, onEvent),
  nixPlanSwitch: (onEvent: (event: ApplyEvent) => void) =>
    callStream<NixSwitchPlan>("nix_plan_switch", {}, onEvent),
  nixSwitch: (fingerprint: string, onEvent: (event: ApplyEvent) => void) =>
    callStream<void>("nix_switch", { fingerprint }, onEvent),
  maintenance: (backend: PackageBackend) => call<MaintenanceInfo[]>("maintenance", { backend }),
  runMaintenance: (action: Maintenance, onEvent: (event: ApplyEvent) => void) =>
    callStream<MaintenanceOutcome>("run_maintenance", { action }, onEvent),
};

// --- the web UI -------------------------------------------------------------

/** The desktop app is always in; a browser may need the password first. */
export async function session(): Promise<Session> {
  if (inTauri) return { password: false, authenticated: true };
  return request<Session>("session");
}

export async function signIn(password: string): Promise<void> {
  const response = await post("login", { password });
  if (response.status === 401) {
    // A wrong password, not a session that ended.
    const text = await response.text().catch(() => "");
    throw new Error(serverError(text) ?? "Wrong password.");
  }
  if (!response.ok) throw await failure(response);
  const body = (await response.json()) as { token: string };
  storeToken(body.token);
}

export function signOut() {
  storeToken(null);
}

/** The web UI is a desktop-app setting; a browser cannot turn it off. */
export const web = {
  status: () => invoke<WebStatus>("web_status"),
  save: (enabled: boolean, port: number, password: string | null) =>
    invoke<WebStatus>("web_save", { enabled, port, password }),
  clearPassword: () => invoke<WebStatus>("web_clear_password"),
  open: () => invoke<string>("web_open"),
};

export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
