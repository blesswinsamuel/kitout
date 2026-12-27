import { invoke, isTauri } from "@tauri-apps/api/core";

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

/** How an outdated item can be upgraded. */
export type Upgrade =
  | { kind: "run"; command: string }
  | { kind: "pin"; version: string };

/** What a mise pin bump changed in kitout.yaml. */
export interface PinBump {
  tool: string;
  profile: string;
  from: string;
  to: string;
}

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
  /** How to upgrade it, when installed and a newer version exists. */
  upgrade: Upgrade | null;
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

/** What a job is doing, streamed while it runs. */
export type ApplyEvent =
  | { type: "stage"; label: string; total: number }
  | { type: "step"; index: number; text: string; command: boolean }
  | { type: "output"; stderr: boolean; text: string };

export type JobStatus = "running" | "succeeded" | "failed" | "interrupted";

export type JobKind =
  | "apply"
  | "applyPackages"
  | "nix"
  | "nixPlanSwitch"
  | "nixSwitch"
  | "maintenance"
  | "upgradePackage";

export interface JobProgress {
  stage: string;
  index: number;
  total: number;
  command: string | null;
}

/** An event as the job log numbers it, so a reader can ask for only the new ones. */
export type JobEvent = ApplyEvent & { seq: number };

export interface JobSnapshot {
  id: string;
  kind: JobKind;
  label: string;
  mutating: boolean;
  status: JobStatus;
  progress: JobProgress | null;
  events: JobEvent[];
  lastSeq: number;
  result: unknown | null;
  error: string | null;
  startedAt: number;
  finishedAt: number | null;
}

export type ApplyLayer = "files" | "packages" | "macos";

/** The operation to start; serialized as `{"type": ...}`. */
export type JobRequest =
  | { type: "apply"; resolutions: Record<string, Resolution>; layers?: ApplyLayer[] }
  | { type: "applyPackages"; backend: PackageBackend }
  | { type: "nix"; action: NixAction }
  | { type: "nixPlanSwitch" }
  | { type: "nixSwitch"; fingerprint: string }
  | { type: "maintenance"; action: Maintenance }
  | { type: "upgradePackage"; kind: PackageKind; name: string };

export type ProviderApi = "openai" | "openai-responses" | "anthropic" | "google";

export interface ProviderTestResult {
  ok: boolean;
  url: string;
  latencyMs: number;
  modelCount: number | null;
  sampleModels: string[];
  error: string | null;
}

export interface HarnessPreviewFile {
  target: string;
  format: "jsonc" | "toml" | "yaml";
  content: string;
}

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
  /** Wire API kitout writes; null when models.dev's SDK is unsupported. */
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
  /** Harness-defined model slots → model id (Claude Code: opus, sonnet, haiku, subagent; OpenCode: small). */
  slots?: Record<string, string>;
  /** Per-agent model overrides → model id. */
  agents?: Record<string, string>;
  /** Ordered fallback models after the default model (OpenClaw). */
  fallbacks?: string[];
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

/** How a remote MCP server is reached; omitted for the harness's default transport. */
export type McpTransport = "streamable-http" | "sse";

/** One MCP server: either `command` (stdio) or `url` (remote), never both. */
export interface McpServer {
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  url?: string;
  transport?: McpTransport;
  /** Header values may be secret refs (`dotenv://`, `keychain://`, `op://`). */
  headers?: Record<string, string>;
}

export interface Agents {
  harnesses?: Record<string, Harness>;
  providers?: Record<string, Provider>;
  mcp?: Record<string, McpServer>;
  skills?: Skills;
}

export interface RegistryVariable {
  name: string;
  description: string | null;
  isRequired: boolean;
  isSecret: boolean;
  default: string | null;
}

export interface RegistryPackage {
  registryType: string;
  identifier: string;
  version: string | null;
  runtimeHint: string | null;
  environmentVariables: RegistryVariable[];
}

export interface RegistryRemote {
  type: string;
  url: string;
  headers: RegistryVariable[];
}

export interface SuggestedMcp {
  name: string;
  server: McpServer;
}

/** One server from the official MCP registry, with what kitout would add for it. */
export interface RegistryServer {
  name: string;
  title: string | null;
  description: string | null;
  version: string;
  websiteUrl: string | null;
  repositoryUrl: string | null;
  packages: RegistryPackage[];
  remotes: RegistryRemote[];
  suggestion: SuggestedMcp | null;
}

export interface McpSearchResults {
  query: string;
  servers: RegistryServer[];
}

export interface SkillInfo {
  name: string;
  description: string | null;
}

export interface ProfileAgents {
  profile: string;
  agents: Agents;
}

export interface ModelSlotSpec {
  key: string;
  label: string;
  /** Where kitout writes the slot, e.g. `env.ANTHROPIC_DEFAULT_OPUS_MODEL`. */
  target: string;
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
  /** Harness-defined named model slots . */
  modelSlots: ModelSlotSpec[];
  /** Config path template for per-agent model overrides; null when unsupported. */
  agentModelPath: string | null;
  /** Config path for ordered fallbacks after the default model; null when unsupported. */
  fallbacksPath: string | null;
  /** Config file MCP servers are merged into; null when unsupported. */
  mcpConfig: string | null;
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
  mcp: Record<string, McpServer>;
  activeHarnesses: ActiveHarness[];
  blocked: string | null;
  skillSources: LockedSkill[];
}

export type SecretScheme = "dotenv" | "keychain" | "op";
export type SecretUseKind = "provider" | "mcp" | "template";

export interface SecretUse {
  kind: SecretUseKind;
  /** Provider id, MCP server name, or template source path. */
  name: string;
  /** Config key such as `apiKey`, `env.NAME` or `headers.Authorization`. */
  field: string | null;
}

/** A secret reference in this host's config, with whether it resolves. Never its value. */
export interface SecretRef {
  reference: string;
  backend: SecretScheme | null;
  resolved: boolean;
  error: string | null;
  uses: SecretUse[];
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

export type ChangeKind =
  | "added"
  | "modified"
  | "deleted"
  | "renamed"
  | "typeChanged"
  | "untracked"
  | "conflicted";

export interface RepoChange {
  path: string;
  kind: ChangeKind;
  staged: boolean;
  unstaged: boolean;
}

export type CheckLevel = "ok" | "warn" | "error";

export interface DoctorCheck {
  category: string;
  name: string;
  level: CheckLevel;
  message: string;
}

export interface DoctorReport {
  checks: DoctorCheck[];
  okCount: number;
  warnCount: number;
  errorCount: number;
}

export interface BackupEntry {
  path: string;
  target: string;
  isDir: boolean;
  size: number;
}

export interface BackupSnapshot {
  id: string;
  timestamp: number | null;
  entries: BackupEntry[];
}

export interface BackupDiff {
  id: string;
  target: string;
  diff: string | null;
}

export interface RepoCommit {
  hash: string;
  subject: string;
  author: string;
  date: string;
}

export interface RepoStatus {
  isGit: boolean;
  branch: string | null;
  detached: boolean;
  upstream: string | null;
  ahead: number;
  behind: number;
  changes: RepoChange[];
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

// --- talking to kitout -----------------------------------------------------

/**
 * The desktop app answers through Tauri's IPC; a browser answers through the
 * HTTP API the app serves, which offers the same calls.
 */
const TOKEN_KEY = "kitout.ui.token";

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
  const out: Record<string, string> = { "Content-Type": "application/json", "X-Kitout-UI": "1" };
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
    return new Error("The kitout web UI is not running. Turn it on in Kitout → Settings → Web UI.");
  }
  return new Error(text || `kitout: request failed (${response.status})`);
}

async function post(name: string, args: unknown): Promise<Response> {
  try {
    return await fetch(`/api/${name}`, {
      method: "POST",
      headers: headers(),
      body: JSON.stringify(args ?? {}),
    });
  } catch {
    throw new Error("Could not reach the kitout web UI. Is it turned on in Settings?");
  }
}

async function request<T>(name: string, args?: unknown): Promise<T> {
  const response = await post(name, args);
  if (!response.ok) throw await failure(response);
  return (await response.json()) as T;
}

function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return inTauri ? invoke<T>(command, args) : request<T>(command, args);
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
  diffAgents: (profile: string, agents: Agents) =>
    call<string | null>("diff_agents", { profile, agents }),
  saveAgents: (profile: string, agents: Agents) => call<void>("save_agents", { profile, agents }),
  secrets: () => call<SecretRef[]>("secrets"),
  setSecret: (reference: string, value: string) =>
    call<void>("set_secret", { reference, value }),
  skillsCheck: () => call<SkillUpdateStatus[]>("skills_check"),
  skillsUpdate: (names: string[], force = false) =>
    call<SkillUpdateReport>("skills_update", { names, force }),
  /** Providers and models from models.dev, cached; `refresh` fetches a new snapshot. */
  models: (refresh = false) => call<ModelsCatalog>("models", { refresh }),
  /** Searches the official MCP registry; only called when the user asks. */
  mcpSearch: (query: string) => call<McpSearchResults>("mcp_search", { query }),
  /** Pings a provider's /models endpoint; resolves secret refs in memory only. */
  testProvider: (provider: Provider) => call<ProviderTestResult>("test_provider", { provider }),
  /** Renders the merged config files kitout will write for a harness (secrets redacted). */
  previewHarness: (harness: string) => call<HarnessPreviewFile[]>("preview_harness", { harness }),
  jobsStart: (request: JobRequest) => call<JobSnapshot>("jobs_start", { request }),
  jobsCurrent: () => call<JobSnapshot | null>("jobs_current"),
  jobsLatest: () => call<JobSnapshot | null>("jobs_latest"),
  jobsGet: (id: string, after: number | null) =>
    call<JobSnapshot>("jobs_get", { id, after }),
  /**
   * Subscribes to live job snapshots over SSE when served by the web UI.
   * Uses fetch so X-Kitout-UI and Bearer auth headers are sent on the request.
   */
  jobsStream: async (
    id: string,
    after: number | null,
    onSnapshot: (snapshot: JobSnapshot) => void,
    signal: AbortSignal,
  ): Promise<void> => {
    const query = after !== null ? `?after=${encodeURIComponent(String(after))}` : "";
    const response = await fetch(`/api/jobs/${encodeURIComponent(id)}/events${query}`, {
      method: "GET",
      headers: headers(),
      signal,
    });
    if (!response.ok) throw await failure(response);
    const reader = response.body?.getReader();
    if (!reader) throw new Error("kitout: response body is empty");
    const decoder = new TextDecoder();
    let buffer = "";
    try {
      while (!signal.aborted) {
        const { done, value } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        let boundary = buffer.indexOf("\n\n");
        while (boundary !== -1) {
          const frame = buffer.slice(0, boundary);
          buffer = buffer.slice(boundary + 2);
          const dataLines = frame
            .split("\n")
            .filter((line) => line.startsWith("data:"))
            .map((line) => line.slice(5).trimStart());
          if (dataLines.length > 0) {
            onSnapshot(JSON.parse(dataLines.join("\n")) as JobSnapshot);
          }
          boundary = buffer.indexOf("\n\n");
        }
      }
    } finally {
      reader.releaseLock();
    }
  },
  nixStatus: () => call<NixStatus>("nix_status"),
  repoStatus: () => call<RepoStatus>("repo_status"),
  repoLog: (limit = 15) => call<RepoCommit[]>("repo_log", { limit }),
  repoFetch: () => call<string>("repo_fetch"),
  repoPull: () => call<string>("repo_pull"),
  repoPush: () => call<string>("repo_push"),
  backups: () => call<BackupSnapshot[]>("backups"),
  backupDiff: (id: string, path: string) => call<BackupDiff>("backup_diff", { id, path }),
  restoreBackup: (id: string, path: string) => call<string>("restore_backup", { id, path }),
  doctor: () => call<DoctorReport>("doctor"),
  maintenance: (backend: PackageBackend) => call<MaintenanceInfo[]>("maintenance", { backend }),
  setMisePin: (tool: string, version: string) =>
    call<PinBump>("set_mise_pin", { tool, version }),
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
