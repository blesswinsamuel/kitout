import type {
  Agents,
  Harness,
  HarnessEntryState,
  HarnessProvider,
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

export const CLAUDE_CODE_ALIASES = [
  { key: "opus", label: "Opus", env: "ANTHROPIC_DEFAULT_OPUS_MODEL" },
  { key: "sonnet", label: "Sonnet", env: "ANTHROPIC_DEFAULT_SONNET_MODEL" },
  { key: "haiku", label: "Haiku", env: "ANTHROPIC_DEFAULT_HAIKU_MODEL" },
  { key: "subagent", label: "Subagent", env: "CLAUDE_CODE_SUBAGENT_MODEL" },
] as const;

export type TabId = "overview" | "harnesses" | "providers" | "skills";

export const tabIds: TabId[] = ["overview", "harnesses", "providers", "skills"];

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
      const aliases: Record<string, string> = {};
      for (const [alias, value] of Object.entries(ps.aliases ?? {})) {
        const trimmed = value?.trim();
        if (trimmed) aliases[alias] = trimmed;
      }
      if (Object.keys(aliases).length > 0) entry.aliases = aliases;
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
