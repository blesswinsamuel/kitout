import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { useQuery } from "@tanstack/react-query";
import { toast } from "sonner";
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
} from "@/lib/agents";
import {
  api,
  errorMessage,
  type Agents,
  type CatalogProvider,
  type Harness,
  type McpSearchResults,
  type McpServer,
  type ModelsCatalog,
  type Provider,
  type ProviderApi,
  type RegistryServer,
  type SkillUpdateStatus,
} from "@/lib/api";

export type AgentsController = ReturnType<typeof useCreateAgentsController>;

const AgentsContext = createContext<AgentsController | null>(null);

export function AgentsProvider({
  value,
  children,
}: {
  value: AgentsController;
  children: ReactNode;
}) {
  return <AgentsContext.Provider value={value}>{children}</AgentsContext.Provider>;
}

export function useAgents(): AgentsController {
  const ctx = useContext(AgentsContext);
  if (!ctx) throw new Error("agents: missing AgentsProvider");
  return ctx;
}

export function useCreateAgentsController(onSaved: () => Promise<void> | void) {
  const infoQuery = useQuery({
    queryKey: ["agentsInfo"],
    queryFn: () => api.agentsInfo(),
  });

  const info = infoQuery.data;
  const infoError = infoQuery.error ? errorMessage(infoQuery.error) : null;
  const infoLoading = infoQuery.isFetching;

  const [profile, setProfile] = useState<string | null>(null);
  const [draft, setDraft] = useState<Agents>({});
  const [tab, setTab] = useState<TabId>("overview");
  const [selectedHarness, setSelectedHarness] = useState<string | null>(null);
  const [addHarnessOpen, setAddHarnessOpen] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [newHarness, setNewHarness] = useState("");
  const [newDir, setNewDir] = useState("");
  const [newProvider, setNewProvider] = useState("");
  const [newMcpName, setNewMcpName] = useState("");
  const [mcpQuery, setMcpQuery] = useState("");
  const [mcpResults, setMcpResults] = useState<McpSearchResults | null>(null);
  const [mcpSearching, setMcpSearching] = useState(false);
  const [mcpSearchError, setMcpSearchError] = useState<string | null>(null);

  const [catalog, setCatalog] = useState<ModelsCatalog | null>(null);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [catalogLoading, setCatalogLoading] = useState(false);

  const [checking, setChecking] = useState(false);
  const [updating, setUpdating] = useState<string | null>(null);
  const [skillStatuses, setSkillStatuses] = useState<Record<string, SkillUpdateStatus>>({});

  const loadCatalog = useCallback(async (refresh: boolean) => {
    setCatalogLoading(true);
    setCatalogError(null);
    try {
      const next = await api.models(refresh);
      setCatalog(next);
      if (refresh) toast.success("Updated models.dev catalog.");
    } catch (e) {
      setCatalogError(errorMessage(e));
    } finally {
      setCatalogLoading(false);
    }
  }, []);

  // Load models.dev catalog lazily when entering Providers or Harnesses tab.
  useEffect(() => {
    if (tab !== "providers" && tab !== "harnesses") return;
    if (catalog || catalogLoading || catalogError) return;
    void loadCatalog(false);
  }, [tab, catalog, catalogLoading, catalogError, loadCatalog]);

  const catalogProviders = useMemo(() => catalog?.providers ?? [], [catalog]);
  const catalogById = useMemo(
    () => new Map(catalogProviders.map((p) => [p.id, p] as const)),
    [catalogProviders],
  );
  const addableProviders = useMemo(
    () =>
      catalogProviders
        .filter((p) => p.api && p.baseUrl)
        .sort((a, b) => a.name.localeCompare(b.name)),
    [catalogProviders],
  );

  const catalogFor = useCallback(
    (id?: string): CatalogProvider | undefined => {
      if (!id) return undefined;
      const direct = catalogById.get(id);
      if (direct) return direct;
      const url = (draft.providers?.[id] ?? info?.providers?.[id])?.baseUrl;
      if (!url) return undefined;
      const normalized = url.replace(/\/+$/, "");
      return catalogProviders.find((p) => p.baseUrl?.replace(/\/+$/, "") === normalized);
    },
    [catalogById, catalogProviders, draft.providers, info?.providers],
  );

  const modelsFor = useCallback((id?: string) => catalogFor(id)?.models ?? [], [catalogFor]);

  const providerLabel = useCallback(
    (id: string) => {
      const name =
        draft.providers?.[id]?.name ??
        info?.providers?.[id]?.name ??
        catalogById.get(id)?.name;
      return name && name !== id ? `${name} (${id})` : id;
    },
    [draft.providers, info?.providers, catalogById],
  );

  const profiles = useMemo(() => info?.profiles ?? [], [info]);
  const activeProfile = useMemo(
    () => profiles.find((p) => p.profile === profile) ?? undefined,
    [profiles, profile],
  );
  const known = useMemo(() => info?.knownHarnesses ?? [], [info]);
  const knownById = useMemo(() => new Map(known.map((h) => [h.id, h] as const)), [known]);
  const isKnown = useCallback((id: string) => knownById.has(id), [knownById]);
  const enabled = useCallback((id: string) => Boolean(draft.harnesses?.[id]), [draft.harnesses]);

  const customHarnessIds = useMemo(
    () =>
      Object.keys(draft.harnesses ?? {})
        .filter((id) => !knownById.has(id))
        .sort((a, b) => a.localeCompare(b)),
    [draft.harnesses, knownById],
  );

  const allHarnessIds = useMemo(
    () => [...known.map((h) => h.id), ...customHarnessIds],
    [known, customHarnessIds],
  );

  const enabledCount = useMemo(
    () => allHarnessIds.filter((id) => Boolean(draft.harnesses?.[id])).length,
    [allHarnessIds, draft.harnesses],
  );

  const providerIds = useMemo(() => sortedProviderIds(draft.providers), [draft.providers]);

  const providerOptions = useCallback(
    (current?: string) => {
      const ids = new Set<string>([
        ...Object.keys(info?.providers ?? {}),
        ...Object.keys(draft.providers ?? {}),
      ]);
      if (current) ids.add(current);
      return [...ids].sort((a, b) => a.localeCompare(b));
    },
    [info?.providers, draft.providers],
  );

  const cleanedDraft = useMemo(() => cleanAgents(draft), [draft]);
  const cleanedSaved = useMemo(
    () => cleanAgents(activeProfile?.agents ?? {}),
    [activeProfile],
  );
  const dirty = Boolean(
    info && activeProfile && stable(cleanedDraft) !== stable(cleanedSaved),
  );

  // Sync profile + draft when info loads or profile switches.
  useEffect(() => {
    if (!info) return;
    let selected = info.profiles.find((p) => p.profile === profile);
    if (!selected) {
      selected = info.profiles.find((p) => hasAgents(p.agents)) ?? info.profiles[0];
      if (selected) setProfile(selected.profile);
    }
    setDraft(clone(selected?.agents));
  }, [info, profile]);

  // Keep a valid harness selected.
  useEffect(() => {
    if (selectedHarness && allHarnessIds.includes(selectedHarness)) return;
    const next =
      allHarnessIds.find((id) => Boolean(draft.harnesses?.[id])) ??
      allHarnessIds.find((id) => info?.activeHarnesses.some((h) => h.id === id)) ??
      allHarnessIds[0] ??
      null;
    setSelectedHarness(next);
  }, [allHarnessIds, selectedHarness, draft.harnesses, info?.activeHarnesses]);

  const selectProfile = (name: string) => {
    setProfile(name);
    setError(null);
  };

  const discardDraft = () => {
    if (!activeProfile) return;
    setDraft(clone(activeProfile.agents));
    setError(null);
  };

  // --- Harness mutations ---------------------------------------------------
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
      entry.agents = { ...(entry.agents ?? {}), [name]: "" };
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

  const harnessProviderIds = (id: string) => sortedProviderIds(draft.harnesses?.[id]?.providers);
  const removeHarness = (id: string) => toggleHarness(id, false);

  const canAddHarness = Boolean(
    newHarness.trim() && !allHarnessIds.includes(newHarness.trim()),
  );

  const addHarness = () => {
    const id = newHarness.trim();
    if (!id || allHarnessIds.includes(id)) return;
    const dir = newDir.trim();
    setDraft((d) => ({
      ...d,
      harnesses: { ...(d.harnesses ?? {}), [id]: dir ? { skillsDir: dir } : {} },
    }));
    setNewHarness("");
    setNewDir("");
    setSelectedHarness(id);
  };

  const closeAddHarness = () => {
    setAddHarnessOpen(false);
    setNewHarness("");
    setNewDir("");
  };

  // --- Provider mutations --------------------------------------------------
  const providerUsage = (pid: string) => {
    const used: string[] = [];
    for (const [hid, settings] of Object.entries(draft.harnesses ?? {})) {
      if (!settings.providers?.[pid]) continue;
      const label = knownById.get(hid)?.label ?? hid;
      const multi = knownById.get(hid)?.multiProvider ?? false;
      const isDef = isDefaultFor(settings.providers, settings.default, pid);
      used.push(multi && isDef ? `${label} (default)` : label);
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
    const id = newProvider.trim();
    if (!id || draft.providers?.[id]) return;
    const entry = catalogById.get(id);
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

  // --- MCP mutations -------------------------------------------------------
  const mcpIds = useMemo(() => sortedMcpIds(draft.mcp), [draft.mcp]);
  const enabledHarnesses = useMemo(
    () =>
      allHarnessIds
        .filter((id) => Boolean(draft.harnesses?.[id]))
        .map((id) => {
          const knownEntry = knownById.get(id);
          return {
            id,
            label: knownEntry?.label ?? id,
            mcpConfig: knownEntry?.mcpConfig ?? null,
          };
        }),
    [allHarnessIds, draft.harnesses, knownById],
  );

  const setMcpServer = (id: string, update: (current: McpServer) => McpServer) =>
    setDraft((d) => {
      const current = d.mcp?.[id];
      if (!current) return d;
      return { ...d, mcp: { ...(d.mcp ?? {}), [id]: update(current) } };
    });

  const uniqueMcpName = (base: string) => {
    const mcp = draft.mcp ?? {};
    if (!mcp[base]) return base;
    let n = 2;
    while (mcp[`${base}-${n}`]) n += 1;
    return `${base}-${n}`;
  };

  const addMcpServer = (base: string, server: McpServer) => {
    const name = uniqueMcpName(base);
    setDraft((d) => ({ ...d, mcp: { ...(d.mcp ?? {}), [name]: server } }));
    setError(null);
    toast.success(`Added ${name} to the draft. Save to write it to kitout.yaml.`);
    return name;
  };

  const canAddMcp = Boolean(
    newMcpName.trim() && !draft.mcp?.[newMcpName.trim()] && validMcpName(newMcpName.trim()),
  );

  const addManualMcp = () => {
    const name = newMcpName.trim();
    if (!name || draft.mcp?.[name] || !validMcpName(name)) return;
    addMcpServer(name, { command: "" });
    setNewMcpName("");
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
    if (mcpSearching) return;
    setMcpSearching(true);
    setMcpSearchError(null);
    try {
      setMcpResults(await api.mcpSearch(mcpQuery.trim()));
    } catch (e) {
      setMcpSearchError(errorMessage(e));
    } finally {
      setMcpSearching(false);
    }
  };

  // --- Skills mutations ----------------------------------------------------
  const source = draft.skills?.source ?? "";
  const setSource = (value: string) =>
    setDraft((d) => {
      const skills = { ...(d.skills ?? {}) };
      if (value.trim()) skills.source = value;
      else delete skills.source;
      return { ...d, skills };
    });

  const conflicts = useMemo(
    () =>
      (info?.activeHarnesses ?? []).flatMap((h) =>
        h.entries
          .filter((entry) => entry.state === "conflict")
          .map((entry) => `${h.id}/${entry.name}`),
      ),
    [info],
  );

  const include = useMemo(() => draft.skills?.include ?? [], [draft.skills?.include]);
  const exclude = useMemo(() => draft.skills?.exclude ?? [], [draft.skills?.exclude]);
  const isSelected = useCallback(
    (name: string) => (include.length > 0 ? include.includes(name) : !exclude.includes(name)),
    [include, exclude],
  );
  const allSkills = useMemo(() => info?.skills ?? [], [info]);
  const linkedSkills = useMemo(
    () => allSkills.filter((skill) => isSelected(skill.name)),
    [allSkills, isSelected],
  );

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
            exc = allSkills.map((s) => s.name);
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
    if (!activeProfile) return;
    setSaving(true);
    setError(null);
    try {
      await api.saveAgents(activeProfile.profile, cleanedDraft);
      await infoQuery.refetch();
      await onSaved();
      toast.success("Saved to kitout.yaml. Review and apply the changes in Changes.");
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const refresh = async () => {
    setError(null);
    await infoQuery.refetch();
  };

  const pinnedSkills = useMemo(() => info?.skillSources ?? [], [info]);
  const statusFor = (name: string) => skillStatuses[name];
  const needsUpdate = (name: string) => {
    const s = skillStatuses[name]?.state;
    return s === "update-available" || s === "unpinned";
  };
  const updatable = pinnedSkills
    .filter((skill) => !skill.dirty && needsUpdate(skill.name))
    .map((skill) => skill.name);
  const shortCommit = (commit: string | null | undefined) =>
    commit ? commit.slice(0, 7) : "unpinned";

  const checkSkills = async () => {
    setChecking(true);
    setError(null);
    try {
      const statuses = await api.skillsCheck();
      setSkillStatuses(Object.fromEntries(statuses.map((s) => [s.name, s])));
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
    try {
      const report = await api.skillsUpdate(names);
      const updated = report.outcomes.filter((o) => o.state === "updated").length;
      const errors = report.outcomes.filter((o) => o.state === "error");
      await infoQuery.refetch();
      await onSaved();
      setSkillStatuses((prev) => {
        const next = { ...prev };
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
            .map((o) => `${o.name}: ${o.error ?? "failed"}`)
            .join("; ")}`,
        );
      } else if (updated > 0) {
        toast.success(
          `Updated ${updated} skill${updated === 1 ? "" : "s"} in the repo. Review and commit the git diff.`,
        );
      } else {
        toast.info("Skills are already up to date.");
      }
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setUpdating(null);
    }
  };

  return {
    info,
    infoError,
    infoLoading,
    isInitialLoading: infoQuery.isLoading,
    profile,
    selectProfile,
    profiles,
    activeProfile,
    draft,
    cleanedDraft,
    dirty,
    discardDraft,
    saving,
    error,
    setError,
    tab,
    setTab,
    selectedHarness,
    setSelectedHarness,
    addHarnessOpen,
    setAddHarnessOpen,
    newHarness,
    setNewHarness,
    newDir,
    setNewDir,
    newProvider,
    setNewProvider,
    catalogById,
    addableProviders,
    catalogError,
    catalogLoading,
    loadCatalog,
    modelsFor,
    providerLabel,
    known,
    knownById,
    isKnown,
    enabled,
    customHarnessIds,
    allHarnessIds,
    enabledCount,
    providerIds,
    providerOptions,
    toggleHarness,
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
    enabledHarnesses,
    setMcpServer,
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
    checking,
    updating,
    checkSkills,
    updateSkills,
  };
}
