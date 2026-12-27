import { invoke, isTauri } from "@tauri-apps/api/core";
import type { Action } from "./generated/Action";
import type { ActiveHarness } from "./generated/ActiveHarness";
import type { Agents } from "./generated/Agents";
import type { AgentsInfo } from "./generated/AgentsInfo";
import type { ApplyEvent } from "./generated/ApplyEvent";
import type { ApplyLayer } from "./generated/ApplyLayer";
import type { ApplyReport } from "./generated/ApplyReport";
import type { ApplyResult } from "./generated/ApplyResult";
import type { BackupDiff } from "./generated/BackupDiff";
import type { BackupEntry } from "./generated/BackupEntry";
import type { BackupSnapshot } from "./generated/BackupSnapshot";
import type { Catalog } from "./generated/Catalog";
import type { CatalogModel } from "./generated/CatalogModel";
import type { CatalogProvider } from "./generated/CatalogProvider";
import type { ChangeKind } from "./generated/ChangeKind";
import type { CheckLevel } from "./generated/CheckLevel";
import type { ClosureChange } from "./generated/ClosureChange";
import type { ClosureChangeKind } from "./generated/ClosureChangeKind";
import type { DoctorCheck } from "./generated/DoctorCheck";
import type { DoctorReport } from "./generated/DoctorReport";
import type { ExistingProvider } from "./generated/ExistingProvider";
import type { Flake } from "./generated/Flake";
import type { FlakeInput } from "./generated/FlakeInput";
import type { Generation } from "./generated/Generation";
import type { Harness } from "./generated/Harness";
import type { HarnessEntry } from "./generated/HarnessEntry";
import type { HarnessEntryState } from "./generated/HarnessEntryState";
import type { HarnessPreviewFile } from "./generated/HarnessPreviewFile";
import type { HarnessProvider } from "./generated/HarnessProvider";
import type { HostSummary } from "./generated/HostSummary";
import type { JobEvent } from "./generated/JobEvent";
import type { JobKind } from "./generated/JobKind";
import type { JobProgress } from "./generated/JobProgress";
import type { JobRequest } from "./generated/JobRequest";
import type { JobSnapshot } from "./generated/JobSnapshot";
import type { JobStatus } from "./generated/JobStatus";
import type { KnownHarness } from "./generated/KnownHarness";
import type { LockedSkill } from "./generated/LockedSkill";
import type { MachineInfo } from "./generated/MachineInfo";
import type { MacosItem } from "./generated/MacosItem";
import type { MacosKind } from "./generated/MacosKind";
import type { Maintenance } from "./generated/Maintenance";
import type { MaintenanceInfo } from "./generated/MaintenanceInfo";
import type { MaintenanceOutcome } from "./generated/MaintenanceOutcome";
import type { McpServer } from "./generated/McpServer";
import type { McpTransport } from "./generated/McpTransport";
import type { MergeFormat } from "./generated/MergeFormat";
import type { Mode } from "./generated/Mode";
import type { ModelSlotSpec } from "./generated/ModelSlotSpec";
import type { NixAction } from "./generated/NixAction";
import type { NixFlavor } from "./generated/NixFlavor";
import type { NixStatus } from "./generated/NixStatus";
import type { Outcome } from "./generated/Outcome";
import type { Overview } from "./generated/Overview";
import type { PackageBackend } from "./generated/PackageBackend";
import type { PackageItem } from "./generated/PackageItem";
import type { PackageKind } from "./generated/PackageKind";
import type { PinBump } from "./generated/PinBump";
import type { Plan } from "./generated/Plan";
import type { PlanItem } from "./generated/PlanItem";
import type { ProfileAgents } from "./generated/ProfileAgents";
import type { ProfilePackage } from "./generated/ProfilePackage";
import type { Provider } from "./generated/Provider";
import type { ProviderApi } from "./generated/ProviderApi";
import type { ProviderTestResult } from "./generated/ProviderTestResult";
import type { RegistryPackage } from "./generated/RegistryPackage";
import type { RegistryRemote } from "./generated/RegistryRemote";
import type { RegistryServer } from "./generated/RegistryServer";
import type { RegistryVariable } from "./generated/RegistryVariable";
import type { RemoteInstallResult } from "./generated/RemoteInstallResult";
import type { RemoteMachine } from "./generated/RemoteMachine";
import type { RemoteOverview } from "./generated/RemoteOverview";
import type { RemoteSetupResult } from "./generated/RemoteSetupResult";
import type { RemoteStatus } from "./generated/RemoteStatus";
import type { RepoChange } from "./generated/RepoChange";
import type { RepoCommit } from "./generated/RepoCommit";
import type { RepoState } from "./generated/RepoState";
import type { RepoStatus } from "./generated/RepoStatus";
import type { Resolution } from "./generated/Resolution";
import type { SearchResults } from "./generated/SearchResults";
import type { SecretRef } from "./generated/SecretRef";
import type { SecretScheme } from "./generated/SecretScheme";
import type { SecretUse } from "./generated/SecretUse";
import type { SecretUseKind } from "./generated/SecretUseKind";
import type { SkillCheckState } from "./generated/SkillCheckState";
import type { SkillInfo } from "./generated/SkillInfo";
import type { SkillUpdateOutcome } from "./generated/SkillUpdateOutcome";
import type { SkillUpdateReport } from "./generated/SkillUpdateReport";
import type { SkillUpdateState } from "./generated/SkillUpdateState";
import type { SkillUpdateStatus } from "./generated/SkillUpdateStatus";
import type { Skills } from "./generated/Skills";
import type { SuggestedMcp } from "./generated/SuggestedMcp";
import type { SwitchPlan } from "./generated/SwitchPlan";
import type { SystemStatus } from "./generated/SystemStatus";
import type { Upgrade } from "./generated/Upgrade";

export type {
  Action,
  ActiveHarness,
  Agents,
  AgentsInfo,
  ApplyEvent,
  ApplyLayer,
  ApplyReport,
  ApplyResult,
  BackupDiff,
  BackupEntry,
  BackupSnapshot,
  Catalog,
  CatalogModel,
  CatalogProvider,
  ChangeKind,
  CheckLevel,
  ClosureChange,
  ClosureChangeKind,
  DoctorCheck,
  DoctorReport,
  ExistingProvider,
  Flake,
  FlakeInput,
  Generation,
  Harness,
  HarnessEntry,
  HarnessEntryState,
  HarnessPreviewFile,
  HarnessProvider,
  HostSummary,
  JobEvent,
  JobKind,
  JobProgress,
  JobRequest,
  JobSnapshot,
  JobStatus,
  KnownHarness,
  LockedSkill,
  MachineInfo,
  MacosItem,
  MacosKind,
  Maintenance,
  MaintenanceInfo,
  MaintenanceOutcome,
  McpServer,
  McpTransport,
  MergeFormat,
  Mode,
  ModelSlotSpec,
  NixAction,
  NixFlavor,
  NixStatus,
  Outcome,
  Overview,
  PackageBackend,
  PackageItem,
  PackageKind,
  PinBump,
  Plan,
  PlanItem,
  ProfileAgents,
  ProfilePackage,
  Provider,
  ProviderApi,
  ProviderTestResult,
  RegistryPackage,
  RegistryRemote,
  RegistryServer,
  RegistryVariable,
  RemoteInstallResult,
  RemoteMachine,
  RemoteOverview,
  RemoteSetupResult,
  RemoteStatus,
  RepoChange,
  RepoCommit,
  RepoState,
  RepoStatus,
  Resolution,
  SearchResults,
  SecretRef,
  SecretScheme,
  SecretUse,
  SecretUseKind,
  SkillCheckState,
  SkillInfo,
  SkillUpdateOutcome,
  SkillUpdateReport,
  SkillUpdateState,
  SkillUpdateStatus,
  Skills,
  SuggestedMcp,
  SwitchPlan,
  SystemStatus,
  Upgrade,
};

// Backwards-friendly aliases matching existing view imports.
export type ModelsCatalog = Catalog;
export type McpSearchResults = SearchResults;
export type NixSystemStatus = SystemStatus;
export type NixGeneration = Generation;
export type NixProfilePackage = ProfilePackage;
export type NixSwitchPlan = SwitchPlan;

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
  remotesList: () => call<RemoteMachine[]>("remotes_list"),
  remotesAdd: (remote: RemoteMachine) => call<RemoteMachine[]>("remotes_add", { remote }),
  remotesRemove: (name: string) => call<RemoteMachine[]>("remotes_remove", { name }),
  remoteStatus: (name?: string) => call<RemoteStatus[]>("remote_status", { name: name ?? null }),
  remotePlan: (name: string) => call<Plan>("remote_plan", { name }),
  remoteApply: (name: string, resolutions: Record<string, Resolution>, layers?: ApplyLayer[]) =>
    call<ApplyReport>("remote_apply", { name, resolutions, layers: layers ?? null }),
  remoteInstall: (name: string) => call<RemoteInstallResult>("remote_install", { name }),
  remoteSetup: (name: string, host: string, dest?: string, repoUrl?: string) =>
    call<RemoteSetupResult>("remote_setup", {
      name,
      host,
      dest: dest ?? null,
      repoUrl: repoUrl ?? null,
    }),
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
