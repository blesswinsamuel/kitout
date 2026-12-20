import { Download, Plus, RefreshCcw, Trash2, TriangleAlert } from "lucide-solid";
import {
  createEffect,
  createMemo,
  createResource,
  createSignal,
  For,
  Match,
  onMount,
  Show,
  Switch,
  type JSX,
} from "solid-js";
import { PageHeader } from "../components/page";
import { Banner } from "../components/banner";
import { OptionSelect } from "../components/option-select";
import { Alert, AlertDescription } from "../components/ui/alert";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../components/ui/card";
import { Checkbox } from "../components/ui/checkbox";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../components/ui/dialog";
import { Input } from "../components/ui/input";
import { RadioGroup, RadioGroupItem } from "../components/ui/radio-group";
import { Switch as ToggleSwitch } from "../components/ui/switch";
import { Tabs, TabsList, TabsTrigger } from "../components/ui/tabs";
import {
  api,
  errorMessage,
  type Agents,
  type CatalogProvider,
  type Harness,
  type HarnessEntryState,
  type HarnessProvider,
  type ModelsCatalog,
  type Provider,
  type ProviderApi,
  type SkillUpdateStatus,
  type Skills,
} from "../lib/api";
import { cn } from "../lib/utils";

const DEFAULT_SOURCE = "agents/skills";

const PROVIDER_APIS: { value: ProviderApi; label: string }[] = [
  { value: "anthropic", label: "Anthropic" },
  { value: "openai", label: "OpenAI Chat Completions" },
  { value: "openai-responses", label: "OpenAI Responses" },
  { value: "google", label: "Google Gemini" },
];

type Tone = "neutral" | "success" | "warning" | "danger" | "primary" | "conflict";

const toneVariants: Record<
  Tone,
  "secondary" | "success-light" | "warning-light" | "destructive-light" | "primary-light" | "outline"
> = {
  neutral: "secondary",
  success: "success-light",
  warning: "warning-light",
  danger: "destructive-light",
  primary: "primary-light",
  conflict: "outline",
};

function ToneBadge(props: {
  tone: Tone;
  children: JSX.Element;
  title?: string;
  class?: string;
}) {
  return (
    <Badge
      variant={toneVariants[props.tone]}
      title={props.title}
      class={cn(
        props.tone === "conflict" && "border-conflict/20 bg-conflict/10 text-conflict",
        props.class,
      )}
    >
      {props.children}
    </Badge>
  );
}

function TabsCount(props: { value: number }) {
  return <Badge variant="secondary">{props.value}</Badge>;
}

const entryMeta: Record<
  HarnessEntryState,
  { label: string; tone: Tone }
> = {
  managed: { label: "Managed", tone: "success" },
  conflict: { label: "Conflict", tone: "conflict" },
  unmanaged: { label: "Unmanaged", tone: "warning" },
};

type TabId = "overview" | "harnesses" | "providers" | "skills";

const tabIds: TabId[] = ["overview", "harnesses", "providers", "skills"];

function clone(agents: Agents | undefined): Agents {
  return JSON.parse(JSON.stringify(agents ?? {})) as Agents;
}

/** Trims and drops empty fields so the YAML stays small. */
function cleanAgents(agents: Agents): Agents {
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

function hasAgents(agents: Agents | undefined): boolean {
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
function stable(value: unknown): string {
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

function sortedProviderIds(providers: Record<string, unknown> | undefined): string[] {
  return Object.keys(providers ?? {}).sort((a, b) => a.localeCompare(b));
}

function isDefaultFor(
  providers: Record<string, unknown> | undefined,
  fallback: string | null | undefined,
  pid: string,
): boolean {
  if (!providers) return false;
  return fallback === pid || (!fallback && Object.keys(providers).length === 1);
}

function apiLabel(api: ProviderApi): string {
  return PROVIDER_APIS.find((entry) => entry.value === api)?.label ?? api;
}

function Field(props: { label: string; hint?: JSX.Element; children: JSX.Element; class?: string }) {
  return (
    <div class={cn("space-y-1.5", props.class)}>
      <span class="block text-[11px] font-medium text-muted-foreground">{props.label}</span>
      {props.children}
      <Show when={props.hint}>
        <span class="block text-[11px] text-muted-foreground">{props.hint}</span>
      </Show>
    </div>
  );
}

function Toggle(props: {
  checked: boolean;
  onChange: (on: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <ToggleSwitch
      size="sm"
      checked={props.checked}
      onChange={props.onChange}
      disabled={props.disabled}
      aria-label={props.label}
      onClick={(e) => e.stopPropagation()}
    />
  );
}

function StatCard(props: {
  label: string;
  value: string | number;
  hint: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={props.onClick}
      class="rounded-lg bg-card px-4 py-3 text-left text-card-foreground ring-1 ring-foreground/10 transition-colors outline-none hover:bg-accent/40 focus-visible:ring-2 focus-visible:ring-ring"
    >
      <div class="text-xs text-muted-foreground">{props.label}</div>
      <div class="text-2xl font-semibold tabular-nums">{props.value}</div>
      <div class="truncate text-[11px] text-muted-foreground">{props.hint}</div>
    </button>
  );
}

function HarnessListItem(props: {
  id: string;
  label: string;
  selected: boolean;
  enabled: boolean;
  onSelect: () => void;
  onToggle: (on: boolean) => void;
}) {
  return (
    <div
      class={cn(
        "flex items-center gap-1 rounded-md pr-1.5 transition-colors",
        props.selected ? "bg-accent" : "hover:bg-accent/50",
      )}
    >
      <button
        type="button"
        onClick={props.onSelect}
        class="flex min-w-0 flex-1 flex-col px-2 py-1 text-left"
      >
        <span class="truncate text-[12px]">{props.label}</span>
        <span class="truncate font-mono text-[10px] text-muted-foreground">{props.id}</span>
      </button>
      <Toggle
        checked={props.enabled}
        onChange={props.onToggle}
        label={`Enable ${props.label}`}
      />
    </div>
  );
}

export function AgentsView(props: { onSaved: () => Promise<void> | void }) {
  const [info, { refetch }] = createResource(api.agentsInfo);
  const [profile, setProfile] = createSignal<string | null>(null);
  const [draft, setDraft] = createSignal<Agents>({});
  const [tab, setTab] = createSignal<TabId>("overview");
  const [selectedHarness, setSelectedHarness] = createSignal<string | null>(null);
  const [addHarnessOpen, setAddHarnessOpen] = createSignal(false);
  const [saving, setSaving] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [notice, setNotice] = createSignal<string | null>(null);
  const [newHarness, setNewHarness] = createSignal("");
  const [newDir, setNewDir] = createSignal("");
  const [newProvider, setNewProvider] = createSignal("");
  const [catalog, setCatalog] = createSignal<ModelsCatalog | null>(null);
  const [catalogError, setCatalogError] = createSignal<string | null>(null);
  const [catalogLoading, setCatalogLoading] = createSignal(false);
  const [checking, setChecking] = createSignal(false);
  const [updating, setUpdating] = createSignal<string | null>(null);
  const [skillStatuses, setSkillStatuses] = createSignal<Record<string, SkillUpdateStatus>>({});

  const loadCatalog = async (refresh: boolean) => {
    setCatalogLoading(true);
    setCatalogError(null);
    try {
      setCatalog(await api.models(refresh));
    } catch (e) {
      setCatalogError(errorMessage(e));
    } finally {
      setCatalogLoading(false);
    }
  };
  onMount(() => void loadCatalog(false));

  const catalogProviders = () => catalog()?.providers ?? [];
  const catalogById = createMemo(
    () => new Map(catalogProviders().map((provider) => [provider.id, provider] as const)),
  );
  const addableProviders = createMemo(() =>
    catalogProviders()
      .filter((provider) => provider.api && provider.baseUrl)
      .sort((a, b) => a.name.localeCompare(b.name)),
  );

  /** The models.dev entry for a configured provider, matched by id, then base URL. */
  const catalogFor = (id?: string): CatalogProvider | undefined => {
    if (!id) return undefined;
    const direct = catalogById().get(id);
    if (direct) return direct;
    const url = (draft().providers?.[id] ?? info()?.providers?.[id])?.baseUrl;
    if (!url) return undefined;
    const normalized = url.replace(/\/+$/, "");
    return catalogProviders().find(
      (provider) => provider.baseUrl?.replace(/\/+$/, "") === normalized,
    );
  };
  const modelsFor = (id?: string) => catalogFor(id)?.models ?? [];
  const providerLabel = (id: string) => {
    const name =
      draft().providers?.[id]?.name ?? info()?.providers?.[id]?.name ?? catalogById().get(id)?.name;
    return name && name !== id ? `${name} (${id})` : id;
  };

  const profiles = () => info()?.profiles ?? [];
  const activeProfile = () => profiles().find((p) => p.profile === profile()) ?? undefined;
  const known = () => info()?.knownHarnesses ?? [];
  const knownById = createMemo(
    () => new Map(known().map((h) => [h.id, h] as const)),
  );
  const isKnown = (id: string) => knownById().has(id);
  const enabled = (id: string) => !!draft().harnesses?.[id];
  const customHarnessIds = () =>
    Object.keys(draft().harnesses ?? {})
      .filter((id) => !isKnown(id))
      .sort((a, b) => a.localeCompare(b));
  const allHarnessIds = () => [...known().map((h) => h.id), ...customHarnessIds()];
  const enabledCount = () => allHarnessIds().filter((id) => enabled(id)).length;
  const providerIds = () => sortedProviderIds(draft().providers);
  const providerOptions = (current?: string) => {
    const ids = new Set<string>([
      ...Object.keys(info()?.providers ?? {}),
      ...Object.keys(draft().providers ?? {}),
    ]);
    if (current) ids.add(current);
    return [...ids].sort((a, b) => a.localeCompare(b));
  };

  const dirty = () => {
    const current = activeProfile();
    if (!info() || !current) return false;
    return (
      stable(cleanAgents(draft())) !== stable(cleanAgents(current.agents ?? {}))
    );
  };

  createEffect(() => {
    const data = info();
    if (!data) return;
    let selected = data.profiles.find((p) => p.profile === profile());
    if (!selected) {
      selected = data.profiles.find((p) => hasAgents(p.agents)) ?? data.profiles[0];
      if (selected) setProfile(selected.profile);
    }
    setDraft(clone(selected?.agents));
  });

  createEffect(() => {
    const ids = allHarnessIds();
    const current = selectedHarness();
    if (current && ids.includes(current)) return;
    const next =
      ids.find((id) => !!draft().harnesses?.[id]) ??
      ids.find((id) => info()?.activeHarnesses.some((h) => h.id === id)) ??
      ids[0] ??
      null;
    setSelectedHarness(next);
  });

  const selectProfile = (name: string) => {
    setProfile(name);
    setError(null);
    setNotice(null);
  };

  const toggleHarness = (id: string, on: boolean) =>
    setDraft((d) => {
      const harnesses = { ...(d.harnesses ?? {}) };
      if (on) harnesses[id] = harnesses[id] ?? {};
      else delete harnesses[id];
      return { ...d, harnesses };
    });

  const setHarness = (id: string, update: (current: Harness) => Harness) =>
    setDraft((d) => {
      const harnesses = { ...(d.harnesses ?? {}) };
      const next = update({ ...(harnesses[id] ?? {}) });
      if (!next.skillsDir?.trim()) delete next.skillsDir;
      if (!next.providers || Object.keys(next.providers).length === 0) {
        delete next.providers;
        delete next.default;
      } else if (!next.default || !next.providers[next.default]) {
        delete next.default;
      }
      harnesses[id] = next;
      return { ...d, harnesses };
    });

  const setSkillsDir = (id: string, value: string) =>
    setHarness(id, (h) => ({ ...h, skillsDir: value }));

  const addHarnessProvider = (id: string, providerId: string) => {
    if (!providerId) return;
    setHarness(id, (h) => {
      const providers = { ...(h.providers ?? {}) };
      if (providers[providerId]) return h;
      providers[providerId] = {};
      return { ...h, providers, default: h.default ?? providerId };
    });
    setNotice(null);
  };

  const removeHarnessProvider = (id: string, providerId: string) =>
    setHarness(id, (h) => {
      const providers = { ...(h.providers ?? {}) };
      delete providers[providerId];
      const ids = Object.keys(providers);
      let def = h.default;
      if (def === providerId) def = ids.length === 1 ? ids[0] : undefined;
      return { ...h, providers, default: def };
    });

  const setHarnessModel = (id: string, providerId: string, value: string) =>
    setHarness(id, (h) => {
      const providers = { ...(h.providers ?? {}) };
      const entry = { ...(providers[providerId] ?? {}) };
      if (value.trim()) entry.model = value;
      else delete entry.model;
      providers[providerId] = entry;
      return { ...h, providers };
    });

  const setHarnessDefault = (id: string, providerId: string) =>
    setHarness(id, (h) => (h.providers?.[providerId] ? { ...h, default: providerId } : h));

  const harnessProviderIds = (id: string) => sortedProviderIds(draft().harnesses?.[id]?.providers);

  const removeHarness = (id: string) => toggleHarness(id, false);

  const addHarness = () => {
    const id = newHarness().trim();
    if (!id || allHarnessIds().includes(id)) return;
    const dir = newDir().trim();
    setDraft((d) => ({
      ...d,
      harnesses: { ...(d.harnesses ?? {}), [id]: dir ? { skillsDir: dir } : {} },
    }));
    setNewHarness("");
    setNewDir("");
    setNotice(null);
    setSelectedHarness(id);
  };

  const closeAddHarness = () => {
    setAddHarnessOpen(false);
    setNewHarness("");
    setNewDir("");
  };

  const canAddHarness = () => {
    const id = newHarness().trim();
    return !!id && !allHarnessIds().includes(id);
  };

  const providerUsage = (pid: string) => {
    const used: string[] = [];
    for (const [hid, settings] of Object.entries(draft().harnesses ?? {})) {
      if (!settings.providers?.[pid]) continue;
      const label = knownById().get(hid)?.label ?? hid;
      const multi = knownById().get(hid)?.multiProvider ?? false;
      const isDefault = isDefaultFor(settings.providers, settings.default, pid);
      used.push(multi && isDefault ? `${label} (default)` : label);
    }
    return used.sort((a, b) => a.localeCompare(b));
  };

  const setProvider = (id: string, patch: Partial<Provider>) =>
    setDraft((d) => {
      const providers = { ...(d.providers ?? {}) };
      const current = providers[id] ?? { api: "anthropic" as ProviderApi, baseUrl: "" };
      providers[id] = { ...current, ...patch };
      return { ...d, providers };
    });

  const addProvider = () => {
    const id = newProvider().trim();
    if (!id || draft().providers?.[id]) return;
    const entry = catalogById().get(id);
    if (entry && (!entry.api || !entry.baseUrl)) {
      setError(
        `models.dev lists ${id} with an SDK loadout cannot configure. Pick another provider or use a custom id.`,
      );
      return;
    }
    let provider: Provider = { api: "anthropic", baseUrl: "" };
    if (entry?.api && entry.baseUrl) {
      provider = { api: entry.api, baseUrl: entry.baseUrl };
      if (entry.name && entry.name !== id) provider.name = entry.name;
      if (entry.env[0]) provider.apiKey = `dotenv://~/.env#${entry.env[0]}`;
    }
    setDraft((d) => ({
      ...d,
      providers: { ...(d.providers ?? {}), [id]: provider },
    }));
    setNewProvider("");
    setNotice(null);
    setError(null);
  };

  const removeProvider = (id: string) =>
    setDraft((d) => {
      const providers = { ...(d.providers ?? {}) };
      delete providers[id];
      const harnesses = { ...(d.harnesses ?? {}) };
      for (const [hid, settings] of Object.entries(harnesses)) {
        if (!settings.providers?.[id]) continue;
        const providers = { ...settings.providers };
        delete providers[id];
        const next = { ...settings, providers };
        if (next.default === id) {
          const ids = Object.keys(providers);
          next.default = ids.length === 1 ? ids[0] : undefined;
        }
        harnesses[hid] = next;
      }
      return { ...d, providers, harnesses };
    });

  const source = () => draft().skills?.source ?? "";
  const setSource = (value: string) =>
    setDraft((d) => {
      const skills = { ...(d.skills ?? {}) };
      if (value.trim()) skills.source = value;
      else delete skills.source;
      return { ...d, skills };
    });

  const conflicts = () =>
    (info()?.activeHarnesses ?? []).flatMap((h) =>
      h.entries
        .filter((entry) => entry.state === "conflict")
        .map((entry) => `${h.id}/${entry.name}`),
    );

  const include = () => draft().skills?.include ?? [];
  const exclude = () => draft().skills?.exclude ?? [];
  const isSelected = (name: string) =>
    include().length > 0 ? include().includes(name) : !exclude().includes(name);
  const allSkills = () => info()?.skills ?? [];
  const linkedSkills = () => allSkills().filter((skill) => isSelected(skill.name));

  const toggleSkill = (name: string, on: boolean) =>
    setDraft((d) => {
      const skills = { ...(d.skills ?? {}) };
      let inc = [...(skills.include ?? [])];
      let exc = [...(skills.exclude ?? [])];
      if (inc.length > 0) {
        if (on) {
          if (!inc.includes(name)) inc.push(name);
          exc = exc.filter((n) => n !== name);
        } else {
          inc = inc.filter((n) => n !== name);
          if (inc.length === 0) {
            // An empty include list means "everything"; exclude every skill
            // instead so turning off the last one really turns it off.
            exc = allSkills().map((s) => s.name);
          }
        }
      } else if (on) {
        exc = exc.filter((n) => n !== name);
      } else if (!exc.includes(name)) {
        exc.push(name);
      }
      skills.include = inc;
      skills.exclude = exc;
      if (inc.length === 0) delete skills.include;
      if (exc.length === 0) delete skills.exclude;
      return { ...d, skills };
    });

  const save = async () => {
    const current = activeProfile();
    if (!current) return;
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      await api.saveAgents(current.profile, cleanAgents(draft()));
      await refetch();
      await props.onSaved();
      setNotice("Saved to loadout.yaml. Review and apply the changes in Changes.");
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const refresh = async () => {
    setError(null);
    setNotice(null);
    await refetch();
  };

  const pinnedSkills = () => info()?.skillSources ?? [];
  const statusFor = (name: string) => skillStatuses()[name];
  const needsUpdate = (name: string) => {
    const state = statusFor(name)?.state;
    return state === "update-available" || state === "unpinned";
  };
  const updatable = () =>
    pinnedSkills()
      .filter((skill) => !skill.dirty && needsUpdate(skill.name))
      .map((skill) => skill.name);
  const shortCommit = (commit: string | null | undefined) =>
    commit ? commit.slice(0, 7) : "unpinned";

  const checkSkills = async () => {
    setChecking(true);
    setError(null);
    setNotice(null);
    try {
      const statuses = await api.skillsCheck();
      setSkillStatuses(Object.fromEntries(statuses.map((status) => [status.name, status])));
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setChecking(false);
    }
  };

  const updateSkills = async (names: string[]) => {
    if (names.length === 0) return;
    setUpdating(names.length === 1 ? names[0] : "all");
    setError(null);
    setNotice(null);
    try {
      const report = await api.skillsUpdate(names);
      const updated = report.outcomes.filter((outcome) => outcome.state === "updated").length;
      const errors = report.outcomes.filter((outcome) => outcome.state === "error");
      await refetch();
      await props.onSaved();
      setSkillStatuses((previous) => {
        const next = { ...previous };
        for (const outcome of report.outcomes) {
          const current = next[outcome.name];
          if (!current) continue;
          if (outcome.state === "updated") {
            next[outcome.name] = {
              ...current,
              pinned: outcome.commit,
              latest: outcome.commit,
              state: "up-to-date",
              error: null,
            };
          } else if (outcome.state === "up-to-date") {
            next[outcome.name] = { ...current, state: "up-to-date", error: null };
          }
        }
        return next;
      });
      if (errors.length > 0) {
        setError(
          `${updated} updated; ${errors
            .map((outcome) => `${outcome.name}: ${outcome.error ?? "failed"}`)
            .join("; ")}`,
        );
      } else if (updated > 0) {
        setNotice(
          `Updated ${updated} skill${updated === 1 ? "" : "s"} in the repo. Review and commit the git diff.`,
        );
      } else {
        setNotice("Skills are already up to date.");
      }
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setUpdating(null);
    }
  };


  return (
    <div class="flex h-full flex-col">
      <PageHeader title="AI agents" subtitle={info() ? `host · ${info()!.host}` : undefined}>
        <Show when={profiles().length > 1}>
          <label class="flex items-center gap-1.5">
            <span class="text-xs text-muted-foreground max-sm:hidden">Profile</span>
            <OptionSelect
              size="sm"
              value={profile()}
              onChange={selectProfile}
              ariaLabel="Profile"
              options={profiles().map((p) => ({
                value: p.profile,
                label: `${p.profile}${hasAgents(p.agents) ? " · configured" : ""}`,
              }))}
            />
          </label>
        </Show>
        <Show when={dirty()}>
          <Badge variant="warning-light" class="max-sm:hidden">
            Unsaved
          </Badge>
        </Show>
        <Button size="sm" variant="outline" onClick={() => void refresh()} disabled={info.loading}>
          <RefreshCcw class={info.loading ? "animate-spin" : ""} />
          Refresh
        </Button>
        <Button
          size="sm"
          onClick={() => void save()}
          disabled={saving() || !activeProfile() || !dirty()}
        >
          {saving() ? "Saving…" : "Save"}
        </Button>
      </PageHeader>

      <Show when={error()}>
        <Banner
          tone="destructive"
          actions={
            <Button variant="ghost" size="sm" onClick={() => setError(null)}>
              Dismiss
            </Button>
          }
        >
          {error()}
        </Banner>
      </Show>
      <Show when={notice()}>
        <Banner
          tone="success"
          actions={
            <Button variant="ghost" size="sm" onClick={() => setNotice(null)}>
              Dismiss
            </Button>
          }
        >
          {notice()}
        </Banner>
      </Show>
      <Show when={info()?.blocked}>
        {(blocked) => (
          <Banner tone="destructive" icon={<TriangleAlert />}>
            {blocked()}
          </Banner>
        )}
      </Show>
      <Show when={conflicts().length > 0}>
        <Banner tone="conflict" icon={<TriangleAlert />}>
          Already on disk, not managed by loadout: {conflicts().join(", ")}. Applying will ask you
          to overwrite, adopt or skip each one in Changes; nothing is replaced automatically.
        </Banner>
      </Show>
      <Show when={info.error}>
        {(err) => (
          <Banner tone="destructive">
            <span class="selectable font-mono">{errorMessage(err())}</span>
          </Banner>
        )}
      </Show>

      <Show when={info()}>
        {(data) => (
          <Show
            when={activeProfile()}
            fallback={
              <div class="p-4 text-xs text-muted-foreground">This host has no profiles.</div>
            }
          >
            {(current) => (
              <>
                <Tabs
                  value={tab()}
                  onChange={(id) => {
                    if (tabIds.includes(id as TabId)) setTab(id as TabId);
                  }}
                >
                  <TabsList class="mx-4 mt-3 self-start">
                    <TabsTrigger value="overview">Overview</TabsTrigger>
                    <TabsTrigger value="harnesses">
                      Harnesses
                      <TabsCount value={enabledCount()} />
                      <Show when={conflicts().length > 0}>
                        <span class="size-1.5 rounded-full bg-destructive" title="Has conflicts" />
                      </Show>
                    </TabsTrigger>
                    <TabsTrigger value="providers">
                      Providers
                      <TabsCount value={providerIds().length} />
                    </TabsTrigger>
                    <TabsTrigger value="skills">
                      Skills
                      <TabsCount value={allSkills().length} />
                    </TabsTrigger>
                  </TabsList>
                </Tabs>
                <div class="min-h-0 flex-1">
                  <Switch>
                    <Match when={tab() === "overview"}>
                      <div class="h-full overflow-y-auto p-4 sm:p-5">
                        <div class="mx-auto max-w-5xl space-y-4">
                          <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
                            <StatCard
                              label="Active harnesses"
                              value={data().activeHarnesses.length}
                              hint={`${enabledCount()} enabled in ${current().profile}`}
                              onClick={() => setTab("harnesses")}
                            />
                            <StatCard
                              label="Providers"
                              value={providerIds().length}
                              hint={`in ${current().profile}`}
                              onClick={() => setTab("providers")}
                            />
                            <StatCard
                              label="Skills linked"
                              value={linkedSkills().length}
                              hint={`of ${allSkills().length} in source`}
                              onClick={() => setTab("skills")}
                            />
                            <StatCard
                              label="Upstream skills"
                              value={pinnedSkills().length}
                              hint="pinned in loadout.lock"
                              onClick={() => setTab("skills")}
                            />
                          </div>

                          <Card class="gap-0">
                            <CardHeader class="border-b">
                              <CardTitle>On this host</CardTitle>
                              <CardDescription>
                                Effective harnesses after all of this host's profiles are merged,
                                with what is on disk.
                              </CardDescription>
                            </CardHeader>
                            <Show
                              when={data().activeHarnesses.length > 0}
                              fallback={
                                <div class="p-4 text-xs text-muted-foreground">
                                  No harness is enabled on this host yet. Enable one in Harnesses.
                                </div>
                              }
                            >
                              <div class="divide-y">
                                <For each={data().activeHarnesses}>
                                  {(h) => (
                                    <div class="space-y-3 p-4">
                                      <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
                                        <span class="text-[13px] font-medium">{h.label}</span>
                                        <span class="font-mono text-[11px] text-muted-foreground">
                                          {h.id}
                                        </span>
                                        <span class="selectable ml-auto truncate font-mono text-[11px] text-muted-foreground">
                                          {h.skillsDir}
                                        </span>
                                      </div>
                                      <div class="grid gap-x-6 gap-y-3 md:grid-cols-2">
                                        <div class="space-y-1.5">
                                          <div class="text-[11px] font-medium text-muted-foreground">
                                            Configured providers
                                          </div>
                                          <Show
                                            when={sortedProviderIds(h.providers).length > 0}
                                            fallback={
                                              <div class="text-[11px] text-muted-foreground">
                                                None configured in the repo.
                                              </div>
                                            }
                                          >
                                            <div class="flex flex-wrap gap-1.5">
                                              <For each={sortedProviderIds(h.providers)}>
                                                {(pid) => {
                                                  const isDefault = () =>
                                                    isDefaultFor(h.providers, h.default, pid);
                                                  return (
                                                    <ToneBadge
                                                      tone={isDefault() ? "success" : "neutral"}
                                                      title={isDefault() ? "Default provider" : undefined}
                                                    >
                                                      {providerLabel(pid)}
                                                      {h.providers[pid]?.model
                                                        ? ` · ${h.providers[pid].model}`
                                                        : ""}
                                                      {isDefault() ? " · default" : ""}
                                                    </ToneBadge>
                                                  );
                                                }}
                                              </For>
                                            </div>
                                          </Show>
                                        </div>
                                        <div class="space-y-1.5">
                                          <div class="text-[11px] font-medium text-muted-foreground">
                                            Skills directory
                                          </div>
                                          <Show
                                            when={h.entries.length > 0}
                                            fallback={
                                              <div class="text-[11px] text-muted-foreground">
                                                Directory is empty.
                                              </div>
                                            }
                                          >
                                            <div class="space-y-1">
                                              <For each={h.entries}>
                                                {(entry) => (
                                                  <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px]">
                                                    <span class="w-40 truncate font-mono">
                                                      {entry.name}
                                                    </span>
                                                    <ToneBadge tone={entryMeta[entry.state].tone}>
                                                      {entryMeta[entry.state].label}
                                                    </ToneBadge>
                                                    <span class="min-w-0 flex-1 truncate text-muted-foreground">
                                                      {entry.kind}
                                                    </span>
                                                  </div>
                                                )}
                                              </For>
                                            </div>
                                          </Show>
                                        </div>
                                        <Show when={h.existingProviders.length > 0}>
                                          <div class="space-y-1.5 md:col-span-2">
                                            <div class="text-[11px] font-medium text-muted-foreground">
                                              Provider config on disk
                                            </div>
                                            <div class="space-y-1">
                                              <For each={h.existingProviders}>
                                                {(provider) => (
                                                  <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px]">
                                                    <span class="w-44 truncate font-mono">
                                                      {provider.id}
                                                      {provider.isDefault ? " (default)" : ""}
                                                    </span>
                                                    <ToneBadge tone={entryMeta[provider.state].tone}>
                                                      {entryMeta[provider.state].label}
                                                    </ToneBadge>
                                                    <span class="min-w-0 flex-1 truncate font-mono text-muted-foreground">
                                                      {[provider.baseUrl, provider.models.join(", ")]
                                                        .filter(Boolean)
                                                        .join(" · ")}
                                                    </span>
                                                  </div>
                                                )}
                                              </For>
                                            </div>
                                          </div>
                                        </Show>
                                      </div>
                                    </div>
                                  )}
                                </For>
                              </div>
                              <div class="border-t px-4 py-2 text-[11px] text-muted-foreground">
                                Applying in Changes links the selected skills into each harness and
                                merges provider settings into their config files. Managed entries
                                were written by loadout; unmanaged entries are left alone; conflicts
                                ask before replacing.
                              </div>
                            </Show>
                          </Card>
                        </div>
                      </div>
                    </Match>

                    <Match when={tab() === "harnesses"}>
                      <div class="flex h-full min-h-0 flex-col md:flex-row">
                        <aside class="hidden w-60 shrink-0 flex-col border-r md:flex">
                          <div class="flex items-center justify-between gap-2 border-b px-3 py-2">
                            <span class="text-[11px] font-medium text-muted-foreground">
                              Harnesses
                            </span>
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() => setAddHarnessOpen(true)}
                            >
                              <Plus /> Custom
                            </Button>
                          </div>
                          <div class="flex-1 space-y-3 overflow-y-auto p-1.5">
                            <div class="space-y-0.5">
                              <div class="px-2 pt-1 pb-0.5 text-[11px] font-medium text-muted-foreground">
                                Built-in
                              </div>
                              <For each={known()}>
                                {(h) => (
                                  <HarnessListItem
                                    id={h.id}
                                    label={h.label}
                                    selected={selectedHarness() === h.id}
                                    enabled={enabled(h.id)}
                                    onSelect={() => setSelectedHarness(h.id)}
                                    onToggle={(on) => toggleHarness(h.id, on)}
                                  />
                                )}
                              </For>
                            </div>
                            <Show when={customHarnessIds().length > 0}>
                              <div class="space-y-0.5">
                                <div class="px-2 pt-1 pb-0.5 text-[11px] font-medium text-muted-foreground">
                                  Custom
                                </div>
                                <For each={customHarnessIds()}>
                                  {(id) => (
                                    <HarnessListItem
                                      id={id}
                                      label={id}
                                      selected={selectedHarness() === id}
                                      enabled={enabled(id)}
                                      onSelect={() => setSelectedHarness(id)}
                                      onToggle={(on) => toggleHarness(id, on)}
                                    />
                                  )}
                                </For>
                              </div>
                            </Show>
                          </div>
                        </aside>

                        <div class="flex items-center gap-2 border-b p-3 md:hidden">
                          <OptionSelect
                            value={selectedHarness()}
                            onChange={(id) => setSelectedHarness(id)}
                            ariaLabel="Harness"
                            options={allHarnessIds().map((id) => ({
                              value: id,
                              label: `${knownById().get(id)?.label ?? id}${enabled(id) ? "" : " (disabled)"}`,
                            }))}
                            class="min-w-0 flex-1"
                          />
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={() => setAddHarnessOpen(true)}
                            aria-label="Add custom harness"
                          >
                            <Plus />
                          </Button>
                        </div>

                        <section class="min-w-0 flex-1 overflow-y-auto">
                          <Show
                            when={selectedHarness()}
                            fallback={
                              <div class="p-6 text-xs text-muted-foreground">
                                Select a harness to configure it.
                              </div>
                            }
                          >
                            {(id) => {
                              const knownEntry = () => knownById().get(id());
                              const settings = () => draft().harnesses?.[id()];
                              const active = () =>
                                info()?.activeHarnesses.find((h) => h.id === id());
                              const configuredIds = () => harnessProviderIds(id());
                              const availableProviders = () =>
                                providerOptions().filter((pid) => !settings()?.providers?.[pid]);
                              return (
                                <div class="mx-auto max-w-3xl space-y-6 p-4 sm:p-5">
                                  <div class="flex flex-wrap items-start justify-between gap-3">
                                    <div class="min-w-0">
                                      <div class="flex flex-wrap items-center gap-2">
                                        <h2 class="text-[15px] font-semibold">
                                          {knownEntry()?.label ?? id()}
                                        </h2>
                                        <Show when={!knownEntry()}>
                                          <Badge variant="secondary">custom</Badge>
                                        </Show>
                                      </div>
                                      <div class="font-mono text-[11px] text-muted-foreground">
                                        {id()}
                                      </div>
                                    </div>
                                    <div class="flex items-center gap-2">
                                      <label class="flex items-center gap-2 text-xs">
                                        <span class="text-muted-foreground">
                                          {enabled(id()) ? "Enabled" : "Disabled"}
                                        </span>
                                        <Toggle
                                          checked={enabled(id())}
                                          onChange={(on) => toggleHarness(id(), on)}
                                          label={`Enable ${knownEntry()?.label ?? id()}`}
                                        />
                                      </label>
                                      <Show when={!knownEntry()}>
                                        <Button
                                          size="icon"
                                          variant="ghost"
                                          aria-label={`Remove ${id()}`}
                                          title="Remove custom harness"
                                          onClick={() => removeHarness(id())}
                                        >
                                          <Trash2 />
                                        </Button>
                                      </Show>
                                    </div>
                                  </div>

                                  <Show
                                    when={enabled(id())}
                                    fallback={
                                      <div class="rounded-md border bg-muted/30 px-3 py-2.5">
                                        <div class="text-xs">
                                          This harness is disabled for the profile{" "}
                                          <span class="font-mono">{current().profile}</span>.
                                        </div>
                                        <div class="mt-0.5 text-[11px] text-muted-foreground">
                                          Enable it to link skills into its directory
                                          {knownEntry()?.providerConfig
                                            ? " and merge provider settings into its config file."
                                            : "."}
                                        </div>
                                        <div class="pt-2">
                                          <Button
                                            size="sm"
                                            variant="outline"
                                            onClick={() => toggleHarness(id(), true)}
                                          >
                                            <Plus /> Enable {knownEntry()?.label ?? id()}
                                          </Button>
                                        </div>
                                      </div>
                                    }
                                  >
                                    <section class="space-y-2">
                                      <h3 class="text-[13px] font-semibold">Skills</h3>
                                      <Field
                                        label="Skills directory"
                                        hint={
                                          knownEntry()?.defaultSkillsDir ? (
                                            <>
                                              Leave empty to use the default{" "}
                                              <span class="font-mono">
                                                {knownEntry()!.defaultSkillsDir}
                                              </span>
                                              .
                                            </>
                                          ) : (
                                            "Required for a custom harness: a ~/… or absolute path."
                                          )
                                        }
                                      >
                                        <Input
                                          value={settings()?.skillsDir ?? ""}
                                          onInput={(e) =>
                                            setSkillsDir(id(), e.currentTarget.value)
                                          }
                                          placeholder={
                                            knownEntry()?.defaultSkillsDir ??
                                            "~/.my-agent/skills"
                                          }
                                          aria-label={`${id()} skills directory`}
                                          class="font-mono"
                                        />
                                      </Field>
                                    </section>

                                    <Show
                                      when={knownEntry()?.providerConfig}
                                      fallback={
                                        <section class="space-y-2">
                                          <h3 class="text-[13px] font-semibold">Providers</h3>
                                          <div class="rounded-md border bg-muted/30 px-3 py-2 text-xs text-muted-foreground">
                                            Skills only — loadout does not write provider config for
                                            this harness.
                                          </div>
                                        </section>
                                      }
                                    >
                                      {(configPath) => (
                                        <section class="space-y-3">
                                          <div>
                                            <h3 class="text-[13px] font-semibold">Providers</h3>
                                            <div class="text-[11px] text-muted-foreground">
                                              Merged into{" "}
                                              <span class="selectable font-mono">
                                                {configPath()}
                                              </span>
                                              .
                                            </div>
                                          </div>
                                          <Show when={configuredIds().length > 0}>
                                            <RadioGroup
                                              value={
                                                settings()?.default ??
                                                (configuredIds().length === 1
                                                  ? configuredIds()[0]
                                                  : "")
                                              }
                                              onChange={(pid) => setHarnessDefault(id(), pid)}
                                              class="space-y-2"
                                            >
                                              <For each={configuredIds()}>
                                                {(pid) => {
                                                  return (
                                                    <div class="flex flex-wrap items-center gap-2 rounded-md border bg-background px-2.5 py-2">
                                                      <Show when={knownEntry()?.multiProvider}>
                                                        <RadioGroupItem
                                                          value={pid}
                                                          aria-label={`${id()}: default provider ${pid}`}
                                                          title="Default provider"
                                                        />
                                                      </Show>
                                                      <span
                                                        class="min-w-32 max-w-56 flex-1 truncate text-[12px]"
                                                        title={pid}
                                                      >
                                                        {providerLabel(pid)}
                                                      </span>
                                                      <Input
                                                        list={`models-${id()}-${pid}`}
                                                        value={
                                                          settings()?.providers?.[pid]?.model ?? ""
                                                        }
                                                        onInput={(e) =>
                                                          setHarnessModel(
                                                            id(),
                                                            pid,
                                                            e.currentTarget.value,
                                                          )
                                                        }
                                                        placeholder={
                                                          modelsFor(pid).length > 0
                                                            ? `Model (${modelsFor(pid).length} available)`
                                                            : "Model (optional)"
                                                        }
                                                        aria-label={`${id()} ${pid} model`}
                                                        class="min-w-36 flex-1 font-mono sm:max-w-72"
                                                      />
                                                      <datalist id={`models-${id()}-${pid}`}>
                                                        <For each={modelsFor(pid)}>
                                                          {(model) => (
                                                            <option value={model.id}>
                                                              {model.name}
                                                            </option>
                                                          )}
                                                        </For>
                                                      </datalist>
                                                      <Button
                                                        size="icon"
                                                        variant="ghost"
                                                        aria-label={`Remove ${pid} from ${id()}`}
                                                        onClick={() =>
                                                          removeHarnessProvider(id(), pid)
                                                        }
                                                      >
                                                        <Trash2 />
                                                      </Button>
                                                    </div>
                                                  );
                                                }}
                                              </For>
                                            </RadioGroup>
                                          </Show>
                                          <Show
                                            when={
                                              knownEntry()?.multiProvider ||
                                              configuredIds().length === 0
                                            }
                                            fallback={
                                              <div class="text-[11px] text-muted-foreground">
                                                {knownEntry()?.label} supports one provider.
                                              </div>
                                            }
                                          >
                                            <div class="flex flex-wrap items-center gap-2">
                                              <Show
                                                when={availableProviders().length > 0}
                                                fallback={
                                                  <span class="text-[11px] text-muted-foreground">
                                                    <Show
                                                      when={providerIds().length === 0}
                                                      fallback="All providers are configured for this harness."
                                                    >
                                                      No providers defined yet.{" "}
                                                      <button
                                                        type="button"
                                                        class="text-primary underline-offset-2 hover:underline"
                                                        onClick={() => setTab("providers")}
                                                      >
                                                        Add one in Providers
                                                      </button>
                                                      .
                                                    </Show>
                                                  </span>
                                                }
                                              >
                                                <OptionSelect
                                                  value={null}
                                                  placeholder="Add provider…"
                                                  onChange={(pid) =>
                                                    addHarnessProvider(id(), pid)
                                                  }
                                                  ariaLabel={`${id()} add provider`}
                                                  options={availableProviders().map((pid) => ({
                                                    value: pid,
                                                    label: providerLabel(pid),
                                                  }))}
                                                  class="w-auto min-w-40 sm:max-w-64"
                                                />
                                              </Show>
                                              <Show
                                                when={
                                                  configuredIds().length > 0 &&
                                                  knownEntry()?.multiProvider
                                                }
                                              >
                                                <span class="text-[11px] text-muted-foreground">
                                                  The selected radio marks the default provider.
                                                </span>
                                              </Show>
                                            </div>
                                          </Show>
                                        </section>
                                      )}
                                    </Show>

                                    <Show when={active()}>
                                      {(host) => (
                                        <section class="space-y-3 border-t pt-4">
                                          <div>
                                            <h3 class="text-[13px] font-semibold">On this host</h3>
                                            <div class="text-[11px] text-muted-foreground">
                                              After merging all of this host's profiles.
                                            </div>
                                          </div>
                                          <div class="grid gap-4 md:grid-cols-2">
                                            <div class="space-y-1.5">
                                              <div class="text-[11px] font-medium text-muted-foreground">
                                                Skills directory
                                              </div>
                                              <div class="selectable truncate font-mono text-[11px] text-muted-foreground">
                                                {host().skillsDir}
                                              </div>
                                              <Show
                                                when={host().entries.length > 0}
                                                fallback={
                                                  <div class="text-[11px] text-muted-foreground">
                                                    Directory is empty.
                                                  </div>
                                                }
                                              >
                                                <div class="space-y-1">
                                                  <For each={host().entries}>
                                                    {(entry) => (
                                                      <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px]">
                                                        <span class="w-40 truncate font-mono">
                                                          {entry.name}
                                                        </span>
                                                        <ToneBadge tone={entryMeta[entry.state].tone}>
                                                          {entryMeta[entry.state].label}
                                                        </ToneBadge>
                                                        <span class="min-w-0 flex-1 truncate text-muted-foreground">
                                                          {entry.kind}
                                                        </span>
                                                      </div>
                                                    )}
                                                  </For>
                                                </div>
                                              </Show>
                                            </div>
                                            <div class="space-y-1.5">
                                              <div class="text-[11px] font-medium text-muted-foreground">
                                                Provider config on disk
                                              </div>
                                              <Show
                                                when={host().existingProviders.length > 0}
                                                fallback={
                                                  <div class="text-[11px] text-muted-foreground">
                                                    No providers found in the harness config.
                                                  </div>
                                                }
                                              >
                                                <div class="space-y-1">
                                                  <For each={host().existingProviders}>
                                                    {(provider) => (
                                                      <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px]">
                                                        <span class="w-36 truncate font-mono">
                                                          {provider.id}
                                                          {provider.isDefault ? " (default)" : ""}
                                                        </span>
                                                        <ToneBadge
                                                          tone={entryMeta[provider.state].tone}
                                                        >
                                                          {entryMeta[provider.state].label}
                                                        </ToneBadge>
                                                        <span class="min-w-0 flex-1 truncate font-mono text-muted-foreground">
                                                          {[
                                                            provider.baseUrl,
                                                            provider.models.join(", "),
                                                          ]
                                                            .filter(Boolean)
                                                            .join(" · ")}
                                                        </span>
                                                      </div>
                                                    )}
                                                  </For>
                                                </div>
                                              </Show>
                                            </div>
                                          </div>
                                          <div class="text-[11px] text-muted-foreground">
                                            Managed entries are linked by loadout; unmanaged entries
                                            are left alone; conflicts ask before replacing when you
                                            apply in Changes.
                                          </div>
                                        </section>
                                      )}
                                    </Show>
                                    <Show when={enabled(id()) && !active()}>
                                      <p class="text-[11px] text-muted-foreground">
                                        Save and refresh to see what this harness has on disk.
                                      </p>
                                    </Show>
                                  </Show>
                                </div>
                              );
                            }}
                          </Show>
                        </section>
                      </div>
                    </Match>

                    <Match when={tab() === "providers"}>
                      <div class="h-full overflow-y-auto p-4 sm:p-5">
                        <div class="mx-auto max-w-4xl space-y-4">
                          <Card class="gap-0">
                            <CardHeader class="border-b">
                              <CardTitle>Providers</CardTitle>
                              <CardDescription>
                                Endpoints harnesses can use. Keys are secret refs, resolved only at
                                apply time.
                              </CardDescription>
                              <CardAction>
                                <Button
                                  size="sm"
                                  variant="outline"
                                  onClick={() => void loadCatalog(true)}
                                  disabled={catalogLoading()}
                                >
                                  <RefreshCcw class={catalogLoading() ? "animate-spin" : ""} />
                                  Update catalog
                                </Button>
                              </CardAction>
                            </CardHeader>
                            <Show when={catalogError()}>
                              <div class="border-b px-4 py-2">
                                <Alert variant="destructive">
                                  <TriangleAlert />
                                  <AlertDescription class="selectable">
                                    models.dev catalog unavailable: {catalogError()}
                                  </AlertDescription>
                                </Alert>
                              </div>
                            </Show>
                            <Show
                              when={providerIds().length > 0}
                              fallback={
                                <div class="p-4 text-xs text-muted-foreground">
                                  No providers yet. Add one below; picking a models.dev provider
                                  fills its API, base URL and default key reference.
                                </div>
                              }
                            >
                              <div class="divide-y">
                                <For each={providerIds()}>
                                  {(id) => {
                                    const provider = () => draft().providers?.[id];
                                    const entry = () => catalogById().get(id);
                                    const usage = () => providerUsage(id);
                                    return (
                                      <Show when={provider()}>
                                        {(p) => (
                                          <div class="space-y-3 p-4">
                                            <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
                                              <span class="font-mono text-[12px] font-medium">
                                                {id}
                                              </span>
                                              <span class="text-[11px] text-muted-foreground">
                                                {apiLabel(p().api)}
                                              </span>
                                              <Show when={entry()}>
                                                {(c) => (
                                                  <ToneBadge
                                                    tone="neutral"
                                                    title={`${c().models.length} models in models.dev`}
                                                  >
                                                    {c().models.length} models
                                                  </ToneBadge>
                                                )}
                                              </Show>
                                              <Show when={usage().length > 0}>
                                                <span class="min-w-0 truncate text-[11px] text-muted-foreground">
                                                  Used by {usage().join(", ")}
                                                </span>
                                              </Show>
                                              <Button
                                                size="icon"
                                                variant="ghost"
                                                class="ml-auto"
                                                aria-label={`Remove provider ${id}`}
                                                title="Remove provider"
                                                onClick={() => removeProvider(id)}
                                              >
                                                <Trash2 />
                                              </Button>
                                            </div>
                                            <div class="grid gap-3 sm:grid-cols-2">
                                              <Field label="Display name">
                                                <Input
                                                  value={p().name ?? ""}
                                                  onInput={(e) =>
                                                    setProvider(id, {
                                                      name: e.currentTarget.value,
                                                    })
                                                  }
                                                  placeholder={id}
                                                  aria-label={`${id} display name`}
                                                />
                                              </Field>
                                              <Field label="API">
                                                <OptionSelect
                                                  value={p().api}
                                                  onChange={(api) =>
                                                    setProvider(id, {
                                                      api: api as ProviderApi,
                                                    })
                                                  }
                                                  ariaLabel={`${id} API`}
                                                  options={PROVIDER_APIS}
                                                  class="w-full"
                                                />
                                              </Field>
                                              <Field label="Base URL">
                                                <Input
                                                  value={p().baseUrl}
                                                  onInput={(e) =>
                                                    setProvider(id, {
                                                      baseUrl: e.currentTarget.value,
                                                    })
                                                  }
                                                  placeholder="https://api.example.com/v1"
                                                  aria-label={`${id} base URL`}
                                                  class="font-mono"
                                                />
                                              </Field>
                                              <Field label="API key ref">
                                                <Input
                                                  value={p().apiKey ?? ""}
                                                  onInput={(e) =>
                                                    setProvider(id, {
                                                      apiKey: e.currentTarget.value,
                                                    })
                                                  }
                                                  placeholder="dotenv://~/.env#MY_API_KEY"
                                                  aria-label={`${id} API key reference`}
                                                  class="font-mono"
                                                />
                                              </Field>
                                            </div>
                                          </div>
                                        )}
                                      </Show>
                                    );
                                  }}
                                </For>
                              </div>
                            </Show>
                            <div class="space-y-1.5 border-t px-4 py-3">
                              <div class="text-[11px] font-medium text-muted-foreground">
                                Add provider
                              </div>
                              <div class="flex flex-wrap items-center gap-2">
                                <Input
                                  list="models-dev-providers"
                                  value={newProvider()}
                                  onInput={(e) => setNewProvider(e.currentTarget.value)}
                                  onKeyDown={(e) => {
                                    if (e.key === "Enter") addProvider();
                                  }}
                                  placeholder="models.dev provider id or custom id"
                                  aria-label="New provider id"
                                  class="w-auto min-w-52 flex-1 font-mono sm:max-w-80"
                                />
                                <datalist id="models-dev-providers">
                                  <For each={addableProviders()}>
                                    {(provider) => (
                                      <option value={provider.id}>{provider.name}</option>
                                    )}
                                  </For>
                                </datalist>
                                <Button
                                  size="sm"
                                  variant="outline"
                                  onClick={addProvider}
                                  disabled={
                                    !newProvider().trim() ||
                                    !!draft().providers?.[newProvider().trim()]
                                  }
                                >
                                  <Plus /> Add provider
                                </Button>
                              </div>
                            </div>
                            <div class="border-t px-4 py-2 text-[11px] text-muted-foreground">
                              Pick a models.dev provider to fill its API, base URL and default key
                              reference; any other id is added as a custom endpoint. Use{" "}
                              <span class="font-mono">dotenv://~/.env#NAME</span>,{" "}
                              <span class="font-mono">keychain://service/account</span> or{" "}
                              <span class="font-mono">op://vault/item/field</span> for the API key.
                              Literal keys are rejected; files that receive a resolved key are
                              written with mode 0600 and their diffs are hidden.
                            </div>
                          </Card>
                        </div>
                      </div>
                    </Match>

                    <Match when={tab() === "skills"}>
                      <div class="h-full overflow-y-auto p-4 sm:p-5">
                        <div class="mx-auto max-w-4xl space-y-4">
                          <Card class="gap-0">
                            <CardHeader class="border-b">
                              <CardTitle>Skills source</CardTitle>
                              <CardDescription>
                                Directory in the repo whose subdirectories hold SKILL.md files.
                              </CardDescription>
                            </CardHeader>
                            <CardContent class="space-y-2 pt-4">
                              <Field
                                label="Source directory"
                                hint={
                                  <>
                                    Relative to the repo. Leave empty to use{" "}
                                    <span class="font-mono">{DEFAULT_SOURCE}</span>.
                                  </>
                                }
                              >
                                <Input
                                  value={source()}
                                  onInput={(e) => setSource(e.currentTarget.value)}
                                  placeholder={DEFAULT_SOURCE}
                                  aria-label="Skills source"
                                  class="font-mono"
                                />
                              </Field>
                              <Show when={(source().trim() || DEFAULT_SOURCE) !== data().source}>
                                <div class="text-[11px] text-warning-foreground">
                                  Save and refresh to rescan the new source.
                                </div>
                              </Show>
                            </CardContent>
                          </Card>

                          <Card class="gap-0">
                            <CardHeader class="border-b">
                              <CardTitle>Skills</CardTitle>
                              <CardDescription>
                                {include().length > 0
                                  ? "Only the checked skills are linked into enabled harnesses."
                                  : "Every skill is linked into enabled harnesses except the unchecked ones."}
                              </CardDescription>
                              <CardAction>
                                <Badge variant="secondary">
                                  {linkedSkills().length} of {allSkills().length} linked
                                </Badge>
                              </CardAction>
                            </CardHeader>
                            <Show
                              when={allSkills().length > 0}
                              fallback={
                                <div class="space-y-1 p-4 text-xs text-muted-foreground">
                                  <div>
                                    No skills found in{" "}
                                    <span class="font-mono">{data().source}</span>.
                                  </div>
                                  <div>
                                    Add a{" "}
                                    <span class="font-mono">&lt;name&gt;/SKILL.md</span> directory
                                    there, then refresh. If you just changed the source, save first.
                                  </div>
                                </div>
                              }
                            >
                              <div class="divide-y">
                                <For each={allSkills()}>
                                  {(skill) => {
                                    const pinned = () =>
                                      pinnedSkills().some((p) => p.name === skill.name);
                                    const inputId = () => `skill-${skill.name}`;
                                    return (
                                      <div class="flex items-start gap-3 px-4 py-2.5 hover:bg-accent/40">
                                        <Checkbox
                                          id={inputId()}
                                          class="mt-0.5"
                                          checked={isSelected(skill.name)}
                                          onChange={(on) => toggleSkill(skill.name, on)}
                                        />
                                        <label for={inputId()} class="min-w-0 flex-1 cursor-pointer">
                                          <span class="flex flex-wrap items-center gap-1.5">
                                            <span class="font-mono text-[12px]">{skill.name}</span>
                                            <Show when={pinned()}>
                                              <Badge variant="secondary">upstream</Badge>
                                            </Show>
                                          </span>
                                          <Show when={skill.description}>
                                            <span class="mt-0.5 block text-[11px] text-muted-foreground">
                                              {skill.description}
                                            </span>
                                          </Show>
                                        </label>
                                      </div>
                                    );
                                  }}
                                </For>
                              </div>
                            </Show>
                          </Card>

                          <Card class="gap-0">
                            <CardHeader class="border-b">
                              <CardTitle>Upstream skills</CardTitle>
                              <CardDescription>
                                Skills pinned to upstream git repositories in loadout.lock.
                              </CardDescription>
                              <CardAction class="flex flex-wrap justify-end gap-1.5">
                                <Button
                                  size="sm"
                                  variant="outline"
                                  onClick={() => void checkSkills()}
                                  disabled={
                                    checking() ||
                                    updating() !== null ||
                                    pinnedSkills().length === 0
                                  }
                                >
                                  <RefreshCcw class={checking() ? "animate-spin" : ""} />
                                  Check for updates
                                </Button>
                                <Show when={updatable().length > 0}>
                                  <Button
                                    size="sm"
                                    onClick={() => void updateSkills(updatable())}
                                    disabled={updating() !== null}
                                  >
                                    <Download
                                      class={updating() === "all" ? "animate-pulse" : ""}
                                    />
                                    {updating() === "all"
                                      ? "Updating…"
                                      : `Update all (${updatable().length})`}
                                  </Button>
                                </Show>
                              </CardAction>
                            </CardHeader>
                            <Show
                              when={pinnedSkills().length > 0}
                              fallback={
                                <div class="p-4 text-xs text-muted-foreground">
                                  No upstream skills pinned in{" "}
                                  <span class="font-mono">loadout.lock</span>. Local skills are
                                  managed directly in the repo.
                                </div>
                              }
                            >
                              <div class="divide-y">
                                <For each={pinnedSkills()}>
                                  {(skill) => {
                                    const status = () => statusFor(skill.name);
                                    const canUpdate = () => !skill.dirty && needsUpdate(skill.name);
                                    return (
                                      <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-4 py-2.5">
                                        <span class="w-52 min-w-0 shrink-0">
                                          <span class="block truncate font-mono text-[12px]">
                                            {skill.name}
                                          </span>
                                          <span class="block truncate font-mono text-[11px] text-muted-foreground">
                                            {skill.source}@{skill.ref}
                                            {skill.path ? ` · ${skill.path}` : ""}
                                          </span>
                                        </span>
                                        <span class="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
                                          <ToneBadge tone={skill.present ? "neutral" : "warning"}>
                                            {skill.present ? "in repo" : "not in repo"}
                                          </ToneBadge>
                                          <Show when={skill.dirty}>
                                            <ToneBadge tone="warning">uncommitted</ToneBadge>
                                          </Show>
                                          <ToneBadge tone={skill.commit ? "neutral" : "warning"}>
                                            {shortCommit(skill.commit)}
                                          </ToneBadge>
                                          <Show when={status()}>
                                            {(current) => (
                                              <>
                                                <Show when={current().state === "up-to-date"}>
                                                  <ToneBadge tone="success">up to date</ToneBadge>
                                                </Show>
                                                <Show
                                                  when={current().state === "update-available"}
                                                >
                                                  <ToneBadge tone="primary">
                                                    {shortCommit(current().pinned)} →{" "}
                                                    {shortCommit(current().latest)}
                                                  </ToneBadge>
                                                </Show>
                                                <Show when={current().state === "unpinned"}>
                                                  <ToneBadge tone="warning">
                                                    unpinned · {shortCommit(current().latest)}
                                                  </ToneBadge>
                                                </Show>
                                                <Show when={current().state === "error"}>
                                                  <ToneBadge tone="danger">check failed</ToneBadge>
                                                </Show>
                                              </>
                                            )}
                                          </Show>
                                          <Show when={status()?.error}>
                                            {(message) => (
                                              <span
                                                class="selectable min-w-0 flex-1 truncate text-[11px] text-destructive"
                                                title={message()}
                                              >
                                                {message()}
                                              </span>
                                            )}
                                          </Show>
                                        </span>
                                        <Show when={status() && needsUpdate(skill.name)}>
                                          <Button
                                            size="sm"
                                            variant="outline"
                                            disabled={!canUpdate() || updating() !== null}
                                            title={
                                              skill.dirty
                                                ? "Commit or discard local changes before updating"
                                                : undefined
                                            }
                                            onClick={() => void updateSkills([skill.name])}
                                          >
                                            <Download />
                                            {updating() === skill.name ? "Updating…" : "Update"}
                                          </Button>
                                        </Show>
                                      </div>
                                    );
                                  }}
                                </For>
                              </div>
                              <div class="border-t px-4 py-2 text-[11px] text-muted-foreground">
                                Checking asks git for each branch head. Updating copies the skill
                                from upstream into this host's skills source and moves its pin;
                                review and commit the git diff. Skills with uncommitted changes are
                                not replaced.
                              </div>
                            </Show>
                          </Card>
                        </div>
                      </div>
                    </Match>
                  </Switch>
                </div>
              </>
            )}
          </Show>
        )}
      </Show>

      <Dialog
        open={addHarnessOpen()}
        onOpenChange={(open) => {
          if (!open) closeAddHarness();
        }}
      >
        <DialogContent class="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Add custom harness</DialogTitle>
          </DialogHeader>
          <div class="space-y-3">
            <Field label="Harness id" hint="Short identifier written to loadout.yaml.">
              <Input
                value={newHarness()}
                onInput={(e) => setNewHarness(e.currentTarget.value)}
                placeholder="another-harness"
                aria-label="New harness name"
                class="font-mono"
              />
            </Field>
            <Field
              label="Skills directory"
              hint="Required for custom harnesses: a ~/… or absolute path."
            >
              <Input
                value={newDir()}
                onInput={(e) => setNewDir(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && canAddHarness()) {
                    addHarness();
                    setAddHarnessOpen(false);
                  }
                }}
                placeholder="~/.another-agent/skills"
                aria-label="New harness skills directory"
                class="font-mono"
              />
            </Field>
            <Show when={newHarness().trim() && allHarnessIds().includes(newHarness().trim())}>
              <div class="text-[11px] text-destructive">
                A harness with this id already exists.
              </div>
            </Show>
          </div>
          <DialogFooter>
            <Button size="sm" variant="outline" onClick={closeAddHarness}>
              Cancel
            </Button>
            <Button
              size="sm"
              onClick={() => {
                addHarness();
                setAddHarnessOpen(false);
              }}
              disabled={!canAddHarness()}
            >
              <Plus /> Add harness
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
