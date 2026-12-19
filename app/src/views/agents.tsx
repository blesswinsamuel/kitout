import { Plus, RefreshCcw, Trash2, TriangleAlert } from "lucide-solid";
import {
  createEffect,
  createMemo,
  createResource,
  createSignal,
  For,
  onMount,
  Show,
} from "solid-js";
import { PageHeader } from "../components/page";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import { Card, CardHeader } from "../components/ui/card";
import {
  api,
  errorMessage,
  type Agents,
  type CatalogProvider,
  type Harness,
  type HarnessEntryState,
  type ModelsCatalog,
  type Provider,
  type ProviderApi,
  type Skills,
} from "../lib/api";
import { cn } from "../lib/cn";

const DEFAULT_SOURCE = "agents/skills";

const PROVIDER_APIS: { value: ProviderApi; label: string }[] = [
  { value: "anthropic", label: "Anthropic" },
  { value: "openai", label: "OpenAI Chat Completions" },
  { value: "openai-responses", label: "OpenAI Responses" },
  { value: "google", label: "Google Gemini" },
];

const entryMeta: Record<
  HarnessEntryState,
  { label: string; tone: "success" | "conflict" | "warning" }
> = {
  managed: { label: "Managed", tone: "success" },
  conflict: { label: "Conflict", tone: "conflict" },
  unmanaged: { label: "Unmanaged", tone: "warning" },
};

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
    const provider = settings.provider?.trim();
    if (provider) {
      harness.provider = provider;
      const model = settings.model?.trim();
      if (model) harness.model = model;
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

export function AgentsView(props: { onSaved: () => Promise<void> | void }) {
  const [info, { refetch }] = createResource(api.agentsInfo);
  const [profile, setProfile] = createSignal<string | null>(null);
  const [draft, setDraft] = createSignal<Agents>({});
  const [saving, setSaving] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [notice, setNotice] = createSignal<string | null>(null);
  const [newHarness, setNewHarness] = createSignal("");
  const [newDir, setNewDir] = createSignal("");
  const [newProvider, setNewProvider] = createSignal("");
  const [catalog, setCatalog] = createSignal<ModelsCatalog | null>(null);
  const [catalogError, setCatalogError] = createSignal<string | null>(null);
  const [catalogLoading, setCatalogLoading] = createSignal(false);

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
    const name = draft().providers?.[id]?.name ?? info()?.providers?.[id]?.name ?? catalogById().get(id)?.name;
    return name && name !== id ? `${name} (${id})` : id;
  };

  const profiles = () => info()?.profiles ?? [];
  const activeProfile = () => profiles().find((p) => p.profile === profile()) ?? undefined;
  const known = () => info()?.knownHarnesses ?? [];
  const isKnown = (id: string) => known().some((h) => h.id === id);
  const harnessEntries = () => Object.entries(draft().harnesses ?? {});
  const customHarnesses = () => harnessEntries().filter(([id]) => !isKnown(id));
  const providerEntries = () => Object.entries(draft().providers ?? {});
  const providerOptions = (current?: string) => {
    const ids = new Set<string>([
      ...Object.keys(info()?.providers ?? {}),
      ...Object.keys(draft().providers ?? {}),
    ]);
    if (current) ids.add(current);
    return [...ids].sort();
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

  const selectProfile = (name: string) => {
    setProfile(name);
    setError(null);
    setNotice(null);
  };

  const enabled = (id: string) => !!draft().harnesses?.[id];

  const toggleHarness = (id: string, on: boolean) =>
    setDraft((d) => {
      const harnesses = { ...(d.harnesses ?? {}) };
      if (on) harnesses[id] = harnesses[id] ?? {};
      else delete harnesses[id];
      return { ...d, harnesses };
    });

  const setHarness = (id: string, patch: Partial<Harness>) =>
    setDraft((d) => {
      const harnesses = { ...(d.harnesses ?? {}) };
      const next: Harness = { ...(harnesses[id] ?? {}), ...patch };
      if (!next.skillsDir?.trim()) delete next.skillsDir;
      if (!next.provider?.trim()) {
        delete next.provider;
        delete next.model;
      } else if (!next.model?.trim()) {
        delete next.model;
      }
      harnesses[id] = next;
      return { ...d, harnesses };
    });

  const setSkillsDir = (id: string, value: string) => setHarness(id, { skillsDir: value });

  const setHarnessProvider = (id: string, value: string) =>
    setHarness(id, { provider: value || undefined, model: value ? draft().harnesses?.[id]?.model : undefined });

  const setHarnessModel = (id: string, value: string) => setHarness(id, { model: value });

  const removeHarness = (id: string) => toggleHarness(id, false);

  const addHarness = () => {
    const id = newHarness().trim();
    if (!id) return;
    const dir = newDir().trim();
    setDraft((d) => ({
      ...d,
      harnesses: { ...(d.harnesses ?? {}), [id]: dir ? { skillsDir: dir } : {} },
    }));
    setNewHarness("");
    setNewDir("");
    setNotice(null);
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
      if (entry.env[0]) provider.apiKey = `env://${entry.env[0]}`;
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
        if (settings.provider === id) {
          const next = { ...settings };
          delete next.provider;
          delete next.model;
          harnesses[hid] = next;
        }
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
            exc = (info()?.skills ?? []).map((s) => s.name);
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

  return (
    <div class="flex h-full flex-col">
      <PageHeader title="AI agents" subtitle={info() ? `host · ${info()!.host}` : undefined}>
        <Button size="sm" variant="outline" onClick={() => void refresh()} disabled={info.loading}>
          <RefreshCcw class={info.loading ? "animate-spin" : ""} />
          Refresh
        </Button>
        <Button size="sm" onClick={() => void save()} disabled={saving() || !activeProfile()}>
          {saving() ? "Saving…" : "Save"}
        </Button>
      </PageHeader>
      <Show when={error()}>
        <div class="flex items-center justify-between gap-4 border-b bg-danger/10 px-4 py-2 text-xs text-danger">
          <span class="selectable">{error()}</span>
          <Button variant="ghost" size="sm" onClick={() => setError(null)}>
            Dismiss
          </Button>
        </div>
      </Show>
      <Show when={notice()}>
        <div class="flex items-center justify-between gap-4 border-b bg-success/10 px-4 py-2 text-xs text-success">
          <span class="selectable">{notice()}</span>
          <Button variant="ghost" size="sm" onClick={() => setNotice(null)}>
            Dismiss
          </Button>
        </div>
      </Show>
      <Show when={info.error}>
        {(err) => (
          <div class="p-4 text-xs text-danger">
            <span class="selectable font-mono">{errorMessage(err())}</span>
          </div>
        )}
      </Show>
      <Show when={info()}>
        {(data) => (
          <div class="flex-1 overflow-y-auto p-4 sm:p-5">
            <div class="mx-auto max-w-3xl space-y-4">
              <Show when={data().blocked}>
                {(blocked) => (
                  <div class="flex items-start gap-2 rounded-md border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger">
                    <TriangleAlert class="mt-0.5 size-3.5 shrink-0" />
                    <span class="selectable">{blocked()}</span>
                  </div>
                )}
              </Show>

              <Show when={conflicts().length > 0}>
                <div class="flex items-start gap-2 rounded-md border border-conflict/40 bg-conflict/10 px-3 py-2 text-xs text-conflict">
                  <TriangleAlert class="mt-0.5 size-3.5 shrink-0" />
                  <span class="selectable">
                    Already on disk, not managed by loadout: {conflicts().join(", ")}. Applying
                    will ask you to overwrite, adopt or skip each one in Changes; nothing is
                    replaced automatically.
                  </span>
                </div>
              </Show>

              <Show when={profiles().length > 1}>
                <div class="flex flex-wrap items-center gap-1">
                  <span class="mr-1 text-xs text-muted-foreground">Profile</span>
                  <For each={profiles()}>
                    {(p) => (
                      <button
                        type="button"
                        onClick={() => selectProfile(p.profile)}
                        class={cn(
                          "flex h-6 items-center gap-1.5 rounded-md border px-2 text-xs transition-colors",
                          profile() === p.profile
                            ? "bg-accent font-medium"
                            : "text-muted-foreground hover:bg-accent/50",
                        )}
                      >
                        {p.profile}
                        <Show when={hasAgents(p.agents)}>
                          <span class="size-1.5 rounded-full bg-primary" />
                        </Show>
                      </button>
                    )}
                  </For>
                </div>
              </Show>

              <Show
                when={activeProfile()}
                fallback={<div class="text-xs text-muted-foreground">This host has no profiles.</div>}
              >
                <div class="text-[11px] text-muted-foreground">
                  Editing profile{" "}
                  <span class="font-mono text-foreground">{activeProfile()!.profile}</span> in{" "}
                  <span class="font-mono">loadout.yaml</span>. Applying links the selected skills into
                  each enabled harness and merges provider settings into their config files.
                </div>

                <Card>
                  <CardHeader
                    title="Providers"
                    description="Model endpoints harnesses can use, with providers and models listed from models.dev. API keys are secret refs, resolved only at apply time."
                  >
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => void loadCatalog(true)}
                      disabled={catalogLoading()}
                    >
                      <RefreshCcw class={catalogLoading() ? "animate-spin" : ""} />
                      Update catalog
                    </Button>
                  </CardHeader>
                  <Show when={catalogError()}>
                    <div class="border-b bg-danger/10 px-4 py-2 text-[11px] text-danger">
                      <span class="selectable">models.dev catalog unavailable: {catalogError()}</span>
                    </div>
                  </Show>
                  <div class="divide-y">
                    <For each={providerEntries()}>
                      {([id, provider]) => (
                        <div class="space-y-1.5 px-4 py-2">
                          <div class="flex flex-wrap items-center gap-2">
                            <span class="flex w-36 shrink-0 items-center gap-1.5">
                              <span class="truncate font-mono text-[12px]">{id}</span>
                              <Show when={catalogById().get(id)}>
                                {(entry) => (
                                  <span
                                    class="shrink-0 text-[10px] text-muted-foreground"
                                    title={`${entry().models.length} models in models.dev`}
                                  >
                                    {entry().models.length}
                                  </span>
                                )}
                              </Show>
                            </span>
                            <input
                              value={provider.name ?? ""}
                              onInput={(e) => setProvider(id, { name: e.currentTarget.value })}
                              placeholder="Display name (optional)"
                              aria-label={`${id} display name`}
                              class="h-7 min-w-32 flex-1 rounded-md border bg-background px-2 text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-9 max-sm:text-base"
                            />
                            <select
                              value={provider.api}
                              onChange={(e) =>
                                setProvider(id, { api: e.currentTarget.value as ProviderApi })
                              }
                              aria-label={`${id} API`}
                              class="h-7 rounded-md border bg-background px-2 text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-9 max-sm:text-base"
                            >
                              <For each={PROVIDER_APIS}>
                                {(api) => <option value={api.value}>{api.label}</option>}
                              </For>
                            </select>
                            <Button
                              size="icon"
                              variant="ghost"
                              aria-label={`Remove provider ${id}`}
                              onClick={() => removeProvider(id)}
                            >
                              <Trash2 />
                            </Button>
                          </div>
                          <div class="flex flex-wrap gap-2">
                            <input
                              value={provider.baseUrl}
                              onInput={(e) => setProvider(id, { baseUrl: e.currentTarget.value })}
                              placeholder="https://api.example.com/v1"
                              aria-label={`${id} base URL`}
                              class="h-7 min-w-40 flex-1 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-9 max-sm:text-base"
                            />
                            <input
                              value={provider.apiKey ?? ""}
                              onInput={(e) => setProvider(id, { apiKey: e.currentTarget.value })}
                              placeholder="API key ref, e.g. env://MY_API_KEY"
                              aria-label={`${id} API key reference`}
                              class="h-7 min-w-40 flex-1 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-9 max-sm:text-base"
                            />
                          </div>
                        </div>
                      )}
                    </For>
                    <div class="flex flex-wrap items-center gap-2 px-4 py-2">
                      <input
                        list="models-dev-providers"
                        value={newProvider()}
                        onInput={(e) => setNewProvider(e.currentTarget.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") addProvider();
                        }}
                        placeholder="models.dev provider id"
                        aria-label="New provider id"
                        class="h-7 w-44 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-9 max-sm:text-base"
                      />
                      <datalist id="models-dev-providers">
                        <For each={addableProviders()}>
                          {(provider) => <option value={provider.id}>{provider.name}</option>}
                        </For>
                      </datalist>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={addProvider}
                        disabled={!newProvider().trim() || !!draft().providers?.[newProvider().trim()]}
                      >
                        <Plus /> Add provider
                      </Button>
                    </div>
                  </div>
                  <div class="border-t px-4 py-2 text-[11px] text-muted-foreground">
                    Pick a models.dev provider to fill its API, base URL and default key reference;
                    any other id is added as a custom endpoint. Use{" "}
                    <span class="font-mono">env://NAME</span>,{" "}
                    <span class="font-mono">dotenv://~/.env#NAME</span>,{" "}
                    <span class="font-mono">keychain://service/account</span> or{" "}
                    <span class="font-mono">op://vault/item/field</span> for the API key. Literal keys
                    are rejected; files that receive a resolved key are written with mode 0600 and
                    their diffs are hidden.
                  </div>
                </Card>

                <Card>
                  <CardHeader
                    title="Harnesses"
                    description="Agent tools that read skills. Enable one to link the skills into its directory and configure its provider."
                  />
                  <div class="divide-y">
                    <For each={known()}>
                      {(h) => {
                        const settings = () => draft().harnesses?.[h.id];
                        return (
                          <div class="px-4 py-2">
                            <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                              <label class="flex w-48 shrink-0 items-center gap-2 text-[13px]">
                                <input
                                  type="checkbox"
                                  checked={enabled(h.id)}
                                  onChange={(e) => toggleHarness(h.id, e.currentTarget.checked)}
                                  class="size-3.5 accent-primary"
                                />
                                <span class="min-w-0">
                                  <span class="block truncate">{h.label}</span>
                                  <span class="block truncate font-mono text-[11px] text-muted-foreground">
                                    {h.id}
                                  </span>
                                </span>
                              </label>
                              <input
                                value={settings()?.skillsDir ?? ""}
                                onInput={(e) => setSkillsDir(h.id, e.currentTarget.value)}
                                disabled={!enabled(h.id)}
                                placeholder={h.defaultSkillsDir}
                                aria-label={`${h.id} skills directory`}
                                class="h-7 min-w-40 flex-1 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40 disabled:opacity-50 max-sm:h-9 max-sm:text-base"
                              />
                            </div>
                            <Show when={enabled(h.id) && h.providerConfig}>
                              <div class="mt-1.5 flex flex-wrap items-center gap-2 pl-5">
                                <select
                                  value={settings()?.provider ?? ""}
                                  onChange={(e) => setHarnessProvider(h.id, e.currentTarget.value)}
                                  aria-label={`${h.id} provider`}
                                  class="h-7 min-w-36 rounded-md border bg-background px-2 text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-9 max-sm:text-base"
                                >
                                  <option value="">No provider</option>
                                  <For each={providerOptions(settings()?.provider)}>
                                    {(id) => <option value={id}>{providerLabel(id)}</option>}
                                  </For>
                                </select>
                                <input
                                  list={`models-${h.id}`}
                                  value={settings()?.model ?? ""}
                                  onInput={(e) => setHarnessModel(h.id, e.currentTarget.value)}
                                  disabled={!settings()?.provider}
                                  placeholder={
                                    modelsFor(settings()?.provider).length > 0
                                      ? `model (${modelsFor(settings()?.provider).length} from models.dev)`
                                      : "model (optional)"
                                  }
                                  aria-label={`${h.id} model`}
                                  class="h-7 min-w-36 flex-1 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40 disabled:opacity-50 max-sm:h-9 max-sm:text-base"
                                />
                                <datalist id={`models-${h.id}`}>
                                  <For each={modelsFor(settings()?.provider)}>
                                    {(model) => <option value={model.id}>{model.name}</option>}
                                  </For>
                                </datalist>
                                <span class="truncate text-[11px] text-muted-foreground">
                                  → <span class="font-mono">{h.providerConfig}</span>
                                </span>
                              </div>
                            </Show>
                            <Show when={enabled(h.id) && !h.providerConfig}>
                              <div class="mt-1 pl-5 text-[11px] text-muted-foreground">
                                Skills only — loadout does not write provider config for this harness.
                              </div>
                            </Show>
                          </div>
                        );
                      }}
                    </For>
                    <For each={customHarnesses()}>
                      {([id, settings]) => (
                        <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-4 py-2">
                          <div class="flex w-48 shrink-0 items-center gap-2 text-[13px]">
                            <input
                              type="checkbox"
                              checked={enabled(id)}
                              onChange={(e) => toggleHarness(id, e.currentTarget.checked)}
                              class="size-3.5 accent-primary"
                            />
                            <span class="truncate font-mono text-[12px]">{id}</span>
                            <Badge tone="neutral">custom</Badge>
                          </div>
                          <input
                            value={settings.skillsDir ?? ""}
                            onInput={(e) => setSkillsDir(id, e.currentTarget.value)}
                            disabled={!enabled(id)}
                            placeholder="~/.my-agent/skills"
                            aria-label={`${id} skills directory`}
                            class="h-7 min-w-40 flex-1 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40 disabled:opacity-50 max-sm:h-9 max-sm:text-base"
                          />
                          <Button
                            size="icon"
                            variant="ghost"
                            aria-label={`Remove ${id}`}
                            onClick={() => removeHarness(id)}
                          >
                            <Trash2 />
                          </Button>
                        </div>
                      )}
                    </For>
                    <div class="flex flex-wrap items-center gap-2 px-4 py-2">
                      <input
                        value={newHarness()}
                        onInput={(e) => setNewHarness(e.currentTarget.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") addHarness();
                        }}
                        placeholder="another-harness"
                        aria-label="New harness name"
                        class="h-7 w-44 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-9 max-sm:text-base"
                      />
                      <input
                        value={newDir()}
                        onInput={(e) => setNewDir(e.currentTarget.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") addHarness();
                        }}
                        placeholder="~/.another-agent/skills"
                        aria-label="New harness skills directory"
                        class="h-7 min-w-40 flex-1 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-9 max-sm:text-base"
                      />
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={addHarness}
                        disabled={!newHarness().trim()}
                      >
                        <Plus /> Add
                      </Button>
                    </div>
                  </div>
                  <div class="border-t px-4 py-2 text-[11px] text-muted-foreground">
                    A custom harness needs an explicit skills directory (`~/…` or an absolute
                    path).
                  </div>
                </Card>

                <Card>
                  <CardHeader
                    title="Skills source"
                    description="Directory in the repo whose subdirectories hold SKILL.md files."
                  />
                  <div class="space-y-2 p-4">
                    <input
                      value={source()}
                      onInput={(e) => setSource(e.currentTarget.value)}
                      placeholder={DEFAULT_SOURCE}
                      aria-label="Skills source"
                      class="h-7 w-full rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40 max-sm:h-9 max-sm:text-base"
                    />
                    <div class="text-[11px] text-muted-foreground">
                      Relative to the repo. Leave empty to use{" "}
                      <span class="font-mono">{DEFAULT_SOURCE}</span>.
                    </div>
                  </div>
                </Card>

                <Card>
                  <CardHeader
                    title="Skills"
                    description={
                      include().length > 0
                        ? "Only the checked skills are linked."
                        : "Every skill is linked except the unchecked ones."
                    }
                  >
                    <Badge tone="neutral">{data().skills.length} found</Badge>
                  </CardHeader>
                  <Show
                    when={data().skills.length > 0}
                    fallback={
                      <div class="space-y-1 p-4 text-xs text-muted-foreground">
                        <div>
                          No skills found in <span class="font-mono">{data().source}</span>.
                        </div>
                        <div>
                          Add a <span class="font-mono">&lt;name&gt;/SKILL.md</span> directory there, then
                          refresh. If you just changed the source, save first.
                        </div>
                      </div>
                    }
                  >
                    <div class="divide-y">
                      <For each={data().skills}>
                        {(skill) => (
                          <label class="flex cursor-pointer items-start gap-2.5 px-4 py-2 hover:bg-accent/40">
                            <input
                              type="checkbox"
                              checked={isSelected(skill.name)}
                              onChange={(e) => toggleSkill(skill.name, e.currentTarget.checked)}
                              class="mt-0.5 size-3.5 accent-primary"
                            />
                            <span class="min-w-0 flex-1">
                              <span class="block font-mono text-[12px]">{skill.name}</span>
                              <Show when={skill.description}>
                                <span class="block text-[11px] text-muted-foreground">
                                  {skill.description}
                                </span>
                              </Show>
                            </span>
                          </label>
                        )}
                      </For>
                    </div>
                  </Show>
                </Card>

                <Card>
                  <CardHeader
                    title="Enabled on this host"
                    description="Effective harnesses after all of this host's profiles are merged."
                  />
                  <Show
                    when={data().activeHarnesses.length > 0}
                    fallback={
                      <div class="p-4 text-xs text-muted-foreground">
                        No harness enabled on this host yet.
                      </div>
                    }
                  >
                    <div class="divide-y">
                      <For each={data().activeHarnesses}>
                        {(h) => (
                          <div class="px-4 py-2">
                            <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-[12px]">
                              <span class="min-w-0 w-48 shrink-0">
                                <span class="block truncate">{h.label}</span>
                                <span class="block truncate font-mono text-[11px] text-muted-foreground">
                                  {h.id}
                                </span>
                              </span>
                              <span class="selectable min-w-0 flex-1 truncate font-mono text-muted-foreground">
                                {h.skillsDir}
                              </span>
                              <Show when={h.provider}>
                                <Badge tone="neutral">
                                  {h.provider}
                                  {h.model ? ` · ${h.model}` : ""}
                                </Badge>
                              </Show>
                            </div>
                            <Show
                              when={h.entries.length > 0}
                              fallback={
                                <div class="pt-1 pl-4 text-[11px] text-muted-foreground">
                                  Directory is empty.
                                </div>
                              }
                            >
                              <div class="mt-1.5 space-y-1 pl-4">
                                <For each={h.entries}>
                                  {(entry) => (
                                    <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px]">
                                      <span class="w-44 truncate font-mono">{entry.name}</span>
                                      <Badge tone={entryMeta[entry.state].tone}>
                                        {entryMeta[entry.state].label}
                                      </Badge>
                                      <span class="min-w-0 flex-1 truncate text-muted-foreground">
                                        {entry.kind}
                                      </span>
                                    </div>
                                  )}
                                </For>
                              </div>
                            </Show>
                          </div>
                        )}
                      </For>
                    </div>
                    <div class="border-t px-4 py-2 text-[11px] text-muted-foreground">
                      Unmanaged entries were not created by loadout and are left alone. Entries
                      already on disk where the repo wants a skill are conflicts; Changes asks
                      before replacing them.
                    </div>
                  </Show>
                </Card>
              </Show>
            </div>
          </div>
        )}
      </Show>
    </div>
  );
}
