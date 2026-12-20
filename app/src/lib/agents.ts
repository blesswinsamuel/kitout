import type {
  Agents,
  Harness,
  HarnessEntryState,
  HarnessProvider,
  McpServer,
  McpTransport,
  Provider,
  ProviderApi,
  Skills,
} from "./api";
import type { Tone } from "../components/tone-badge";

export const DEFAULT_SOURCE = "agents/skills";

export const PROVIDER_APIS: { value: ProviderApi; label: string }[] = [
  { value: "anthropic", label: "Anthropic" },
  { value: "openai", label: "OpenAI Chat Completions" },
  { value: "openai-responses", label: "OpenAI Responses" },
  { value: "google", label: "Google Gemini" },
];

export const entryMeta: Record<HarnessEntryState, { label: string; tone: Tone }> = {
  managed: { label: "Managed", tone: "success" },
  conflict: { label: "Conflict", tone: "conflict" },
  unmanaged: { label: "Unmanaged", tone: "warning" },
};

export type TabId = "overview" | "harnesses" | "mcp" | "providers" | "skills";

export const tabIds: TabId[] = ["overview", "harnesses", "mcp", "providers", "skills"];

export const MCP_TRANSPORTS: { value: McpTransport; label: string }[] = [
  { value: "streamable-http", label: "Streamable HTTP" },
  { value: "sse", label: "SSE" },
];

function cleanStringMap(map: Record<string, string> | undefined): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [key, value] of Object.entries(map ?? {})) {
    const name = key.trim();
    const trimmed = value?.trim();
    if (name && trimmed) out[name] = trimmed;
  }
  return out;
}

export function clone(agents: Agents | undefined): Agents {
  return JSON.parse(JSON.stringify(agents ?? {})) as Agents;
}

/** Trims and drops empty fields so the YAML stays small. */
export function cleanAgents(agents: Agents): Agents {
  const out: Agents = {};
  const providers: Record<string, Provider> = {};
  for (const [id, settings] of Object.entries(agents.providers ?? {})) {
    const name = id.trim();
    if (!name) continue;
    const provider: Provider = { api: settings.api, baseUrl: settings.baseUrl.trim() };
    const display = settings.name?.trim();
    if (display) provider.name = display;
    const apiKey = settings.apiKey?.trim();
    if (apiKey) provider.apiKey = apiKey;
    providers[name] = provider;
  }
  if (Object.keys(providers).length > 0) out.providers = providers;
  const harnesses: Record<string, Harness> = {};
  for (const [id, settings] of Object.entries(agents.harnesses ?? {})) {
    const name = id.trim();
    if (!name) continue;
    const harness: Harness = {};
    const dir = settings.skillsDir?.trim();
    if (dir) harness.skillsDir = dir;
    const configured: Record<string, HarnessProvider> = {};
    for (const [pid, ps] of Object.entries(settings.providers ?? {})) {
      const name = pid.trim();
      if (!name) continue;
      const entry: HarnessProvider = {};
      const model = ps.model?.trim();
      if (model) entry.model = model;
      const slots: Record<string, string> = {};
      for (const [slot, value] of Object.entries(ps.slots ?? {})) {
        const trimmed = value?.trim();
        if (trimmed) slots[slot] = trimmed;
      }
      if (Object.keys(slots).length > 0) entry.slots = slots;
      const agents: Record<string, string> = {};
      for (const [agent, value] of Object.entries(ps.agents ?? {})) {
        const trimmed = value?.trim();
        if (trimmed) agents[agent] = trimmed;
      }
      if (Object.keys(agents).length > 0) entry.agents = agents;
      const fallbacks = (ps.fallbacks ?? [])
        .map((value) => value?.trim() ?? "")
        .filter((value) => value.length > 0);
      if (fallbacks.length > 0) entry.fallbacks = fallbacks;
      configured[name] = entry;
    }
    if (Object.keys(configured).length > 0) {
      harness.providers = configured;
      const def = settings.default?.trim();
      if (def && configured[def]) harness.default = def;
    }
    harnesses[name] = harness;
  }
  if (Object.keys(harnesses).length > 0) out.harnesses = harnesses;
  const mcp: Record<string, McpServer> = {};
  for (const [id, settings] of Object.entries(agents.mcp ?? {})) {
    const name = id.trim();
    if (!name) continue;
    const server: McpServer = {};
    if (settings.url !== undefined) {
      server.url = settings.url.trim();
      if (settings.transport) server.transport = settings.transport;
      const headers = cleanStringMap(settings.headers);
      if (Object.keys(headers).length > 0) server.headers = headers;
    } else {
      server.command = settings.command?.trim() ?? "";
      const args = (settings.args ?? []).map((arg) => arg.trim()).filter(Boolean);
      if (args.length > 0) server.args = args;
      const env = cleanStringMap(settings.env);
      if (Object.keys(env).length > 0) server.env = env;
    }
    mcp[name] = server;
  }
  if (Object.keys(mcp).length > 0) out.mcp = mcp;
  const skills: Skills = {};
  const source = agents.skills?.source?.trim();
  if (source) skills.source = source;
  const include = [...new Set((agents.skills?.include ?? []).map((s) => s.trim()).filter(Boolean))];
  const exclude = [...new Set((agents.skills?.exclude ?? []).map((s) => s.trim()).filter(Boolean))];
  if (include.length > 0) skills.include = include;
  if (exclude.length > 0) skills.exclude = exclude;
  if (skills.source || skills.include || skills.exclude) out.skills = skills;
  return out;
}

export function hasAgents(agents: Agents | undefined): boolean {
  if (!agents) return false;
  return (
    Object.keys(agents.harnesses ?? {}).length > 0 ||
    Object.keys(agents.providers ?? {}).length > 0 ||
    Object.keys(agents.mcp ?? {}).length > 0 ||
    !!agents.skills?.source ||
    (agents.skills?.include?.length ?? 0) > 0 ||
    (agents.skills?.exclude?.length ?? 0) > 0
  );
}

/** Order-independent serialization, for comparing a draft with what is saved. */
export function stable(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(stable).join(",")}]`;
  if (value && typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>)
      .filter(([, item]) => item !== undefined && item !== null)
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([key, item]) => `${JSON.stringify(key)}:${stable(item)}`);
    return `{${entries.join(",")}}`;
  }
  return JSON.stringify(value);
}

export function sortedProviderIds(providers: Record<string, unknown> | undefined): string[] {
  return Object.keys(providers ?? {}).sort((a, b) => a.localeCompare(b));
}

export function sortedMcpIds(servers: Record<string, unknown> | undefined): string[] {
  return Object.keys(servers ?? {}).sort((a, b) => a.localeCompare(b));
}

/** MCP server names match the backend rule: letters, digits, `-` and `_`. */
export function validMcpName(name: string): boolean {
  return /^[A-Za-z0-9_-]+$/.test(name);
}

export function isDefaultFor(
  providers: Record<string, unknown> | undefined,
  fallback: string | null | undefined,
  pid: string,
): boolean {
  if (!providers) return false;
  return fallback === pid || (!fallback && Object.keys(providers).length === 1);
}

export function apiLabel(api: ProviderApi): string {
  return PROVIDER_APIS.find((entry) => entry.value === api)?.label ?? api;
}
