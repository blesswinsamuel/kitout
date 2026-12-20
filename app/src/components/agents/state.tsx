import {
  createContext,
  createEffect,
  createMemo,
  createResource,
  createSignal,
  useContext,
  type ParentProps,
} from "solid-js";
import {
  api,
  errorMessage,
  type Agents,
  type AgentsInfo,
  type CatalogProvider,
  type Harness,
  type McpSearchResults,
  type McpServer,
  type ModelsCatalog,
  type Provider,
  type ProviderApi,
  type RegistryServer,
  type SkillUpdateStatus,
} from "../../lib/api";
import {
  cleanAgents,
  clone,
  hasAgents,
  isDefaultFor,
  sortedMcpIds,
  sortedProviderIds,
  stable,
  type TabId,
  validMcpName,
} from "../../lib/agents";

interface AgentsState {
  info: AgentsInfo | null;
  error: string | null;
}

export type AgentsController = ReturnType<typeof createAgentsController>;

const AgentsContext = createContext<AgentsController>();

export function AgentsProvider(props: ParentProps<{ value: AgentsController }>) {
  return <AgentsContext.Provider value={props.value}>{props.children}</AgentsContext.Provider>;
}

export function useAgents(): AgentsController {
  const controller = useContext(AgentsContext);
  if (!controller) throw new Error("agents: missing AgentsProvider");
  return controller;
}

export function createAgentsController(onSaved: () => Promise<void> | void) {
  let previousInfo: AgentsInfo | null = null;
  const [state, { refetch }] = createResource(async (): Promise<AgentsState> => {
    try {
      const info = await api.agentsInfo();
      previousInfo = info;
      return { info, error: null };
    } catch (e) {
      return { info: previousInfo, error: errorMessage(e) };
    }
  });
  const info = () => state()?.info ?? undefined;
  const infoError = () => state()?.error ?? null;
  const infoLoading = () => state.loading;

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
  const [newMcpName, setNewMcpName] = createSignal("");
  const [mcpQuery, setMcpQuery] = createSignal("");
  const [mcpResults, setMcpResults] = createSignal<McpSearchResults | null>(null);
  const [mcpSearching, setMcpSearching] = createSignal(false);
  const [mcpSearchError, setMcpSearchError] = createSignal<string | null>(null);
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
  const knownById = createMemo(() => new Map(known().map((h) => [h.id, h] as const)));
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

  const cleanedDraft = createMemo(() => cleanAgents(draft()));
  const cleanedSaved = createMemo(() => cleanAgents(activeProfile()?.agents ?? {}));
  const dirty = () => {
    if (!info() || !activeProfile()) return false;
    return stable(cleanedDraft()) !== stable(cleanedSaved());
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

  const setHarnessSlot = (id: string, providerId: string, slot: string, value: string) =>
    setHarness(id, (h) => {
      const providers = { ...(h.providers ?? {}) };
      const entry = { ...(providers[providerId] ?? {}) };
      const slots = { ...(entry.slots ?? {}) };
      if (value.trim()) slots[slot] = value;
      else delete slots[slot];
      if (Object.keys(slots).length > 0) entry.slots = slots;
      else delete entry.slots;
      providers[providerId] = entry;
      return { ...h, providers };
    });

  const setHarnessAgent = (
    id: string,
    providerId: string,
    agent: string,
    value: string,
  ) =>
    setHarness(id, (h) => {
      const providers = { ...(h.providers ?? {}) };
      const entry = { ...(providers[providerId] ?? {}) };
      const agents = { ...(entry.agents ?? {}) };
      if (value.trim()) agents[agent] = value;
      else delete agents[agent];
      if (Object.keys(agents).length > 0) entry.agents = agents;
      else delete entry.agents;
      providers[providerId] = entry;
      return { ...h, providers };
    });

  const addHarnessAgent = (id: string, providerId: string, agent: string) => {
    const name = agent.trim();
    if (!name) return;
    setHarness(id, (h) => {
      const providers = { ...(h.providers ?? {}) };
      const entry = { ...(providers[providerId] ?? {}) };
      if (entry.agents?.[name] !== undefined) return h;
      const agents = { ...(entry.agents ?? {}), [name]: "" };
      entry.agents = agents;
      providers[providerId] = entry;
      return { ...h, providers };
    });
  };

  const removeHarnessAgent = (id: string, providerId: string, agent: string) =>
    setHarness(id, (h) => {
      const providers = { ...(h.providers ?? {}) };
      const entry = { ...(providers[providerId] ?? {}) };
      const agents = { ...(entry.agents ?? {}) };
      delete agents[agent];
      if (Object.keys(agents).length > 0) entry.agents = agents;
      else delete entry.agents;
      providers[providerId] = entry;
      return { ...h, providers };
    });

  const setHarnessFallbacks = (id: string, providerId: string, fallbacks: string[]) =>
    setHarness(id, (h) => {
      const providers = { ...(h.providers ?? {}) };
      const entry = { ...(providers[providerId] ?? {}) };
      if (fallbacks.length > 0) entry.fallbacks = fallbacks;
      else delete entry.fallbacks;
      providers[providerId] = entry;
      return { ...h, providers };
    });

  const setHarnessDefault = (id: string, providerId: string) =>
    setHarness(id, (h) => {
      if (!h.providers?.[providerId]) return h;
      const providers = { ...h.providers };
      for (const [pid, entry] of Object.entries(providers)) {
        if (pid === providerId || !entry.fallbacks) continue;
        const next = { ...entry };
        delete next.fallbacks;
        providers[pid] = next;
      }
      return { ...h, default: providerId };
    });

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
        `models.dev lists ${id} with an SDK kitout cannot configure. Pick another provider or use a custom id.`,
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
        const remaining = { ...settings.providers };
        delete remaining[id];
        const next = { ...settings, providers: remaining };
        if (next.default === id) {
          const ids = Object.keys(remaining);
          next.default = ids.length === 1 ? ids[0] : undefined;
        }
        harnesses[hid] = next;
      }
      return { ...d, providers, harnesses };
    });

  const mcpIds = () => sortedMcpIds(draft().mcp);
  const mcpTargets = () =>
    allHarnessIds()
      .filter((id) => enabled(id))
      .map((id) => knownById().get(id))
      .filter((harness) => !!harness?.mcpConfig);
  const enabledHarnesses = () =>
    allHarnessIds()
      .filter((id) => enabled(id))
      .map((id) => {
        const known = knownById().get(id);
        return {
          id,
          label: known?.label ?? id,
          mcpConfig: known?.mcpConfig ?? null,
        };
      });

  const setMcpServer = (id: string, update: (current: McpServer) => McpServer) =>
    setDraft((d) => {
      const current = d.mcp?.[id];
      if (!current) return d;
      return { ...d, mcp: { ...(d.mcp ?? {}), [id]: update(current) } };
    });

  const uniqueMcpName = (base: string) => {
    const mcp = draft().mcp ?? {};
    if (!mcp[base]) return base;
    let n = 2;
    while (mcp[`${base}-${n}`]) n += 1;
    return `${base}-${n}`;
  };

  const addMcpServer = (base: string, server: McpServer) => {
    const name = uniqueMcpName(base);
    setDraft((d) => ({ ...d, mcp: { ...(d.mcp ?? {}), [name]: server } }));
    setError(null);
    setNotice(`Added ${name} to the draft. Save to write it to kitout.yaml.`);
    return name;
  };

  const addManualMcp = () => {
    const name = newMcpName().trim();
    if (!name || draft().mcp?.[name] || !validMcpName(name)) return;
    addMcpServer(name, { command: "" });
    setNewMcpName("");
  };

  const canAddMcp = () => {
    const name = newMcpName().trim();
    return !!name && !draft().mcp?.[name] && validMcpName(name);
  };

  const addRegistryServer = (entry: RegistryServer) => {
    if (!entry.suggestion) return;
    const server = JSON.parse(JSON.stringify(entry.suggestion.server)) as McpServer;
    addMcpServer(entry.suggestion.name, server);
  };

  const removeMcpServer = (id: string) =>
    setDraft((d) => {
      const mcp = { ...(d.mcp ?? {}) };
      delete mcp[id];
      return { ...d, mcp };
    });

  const setMcpMode = (id: string, mode: "stdio" | "remote") =>
    setMcpServer(id, () => (mode === "remote" ? { url: "" } : { command: "" }));

  const setMcpArgs = (id: string, value: string) =>
    setMcpServer(id, (s) => ({ ...s, args: value.split("\n") }));

  const searchMcpRegistry = async () => {
    if (mcpSearching()) return;
    setMcpSearching(true);
    setMcpSearchError(null);
    try {
      setMcpResults(await api.mcpSearch(mcpQuery().trim()));
    } catch (e) {
      setMcpSearchError(errorMessage(e));
    } finally {
      setMcpSearching(false);
    }
  };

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
      await api.saveAgents(current.profile, cleanedDraft());
      await refetch();
      await onSaved();
      setNotice("Saved to kitout.yaml. Review and apply the changes in Changes.");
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
      await onSaved();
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

  // The models.dev catalog is only fetched once a tab that uses it opens, so
  // the rest of the page renders without waiting on the network.
  createEffect(() => {
    const current = tab();
    if (current !== "providers" && current !== "harnesses") return;
    if (catalog() || catalogLoading() || catalogError()) return;
    void loadCatalog(false);
  });

  return {
    state,
    info,
    infoError,
    infoLoading,
    refetch,
    profile,
    setProfile,
    draft,
    setDraft,
    tab,
    setTab,
    selectedHarness,
    setSelectedHarness,
    addHarnessOpen,
    setAddHarnessOpen,
    saving,
    error,
    setError,
    notice,
    setNotice,
    newHarness,
    setNewHarness,
    newDir,
    setNewDir,
    newProvider,
    setNewProvider,
    catalog,
    catalogError,
    catalogLoading,
    loadCatalog,
    checking,
    updating,
    skillStatuses,
    catalogProviders,
    catalogById,
    addableProviders,
    catalogFor,
    modelsFor,
    providerLabel,
    profiles,
    activeProfile,
    known,
    knownById,
    isKnown,
    enabled,
    customHarnessIds,
    allHarnessIds,
    enabledCount,
    providerIds,
    providerOptions,
    dirty,
    selectProfile,
    toggleHarness,
    setHarness,
    setSkillsDir,
    addHarnessProvider,
    removeHarnessProvider,
    setHarnessModel,
    setHarnessSlot,
    setHarnessAgent,
    addHarnessAgent,
    removeHarnessAgent,
    setHarnessFallbacks,
    setHarnessDefault,
    harnessProviderIds,
    removeHarness,
    addHarness,
    closeAddHarness,
    canAddHarness,
    providerUsage,
    setProvider,
    addProvider,
    removeProvider,
    newMcpName,
    setNewMcpName,
    mcpQuery,
    setMcpQuery,
    mcpResults,
    mcpSearching,
    mcpSearchError,
    mcpIds,
    mcpTargets,
    enabledHarnesses,
    setMcpServer,
    addMcpServer,
    addManualMcp,
    canAddMcp,
    addRegistryServer,
    removeMcpServer,
    setMcpMode,
    setMcpArgs,
    searchMcpRegistry,
    source,
    setSource,
    conflicts,
    include,
    exclude,
    isSelected,
    allSkills,
    linkedSkills,
    toggleSkill,
    save,
    refresh,
    pinnedSkills,
    statusFor,
    needsUpdate,
    updatable,
    shortCommit,
    checkSkills,
    updateSkills,
  };
}
