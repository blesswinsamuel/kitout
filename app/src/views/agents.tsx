import { Plus, RefreshCcw, Trash2, TriangleAlert } from "lucide-solid";
import { createEffect, createResource, createSignal, For, Show } from "solid-js";
import { PageHeader } from "../components/page";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import { Card, CardHeader } from "../components/ui/card";
import {
  api,
  errorMessage,
  type Agents,
  type Harness,
  type HarnessEntryState,
  type Skills,
} from "../lib/api";
import { cn } from "../lib/cn";

const DEFAULT_SOURCE = "agents/skills";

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
  const harnesses: Record<string, Harness> = {};
  for (const [id, settings] of Object.entries(agents.harnesses ?? {})) {
    const name = id.trim();
    if (!name) continue;
    const dir = settings.skillsDir?.trim();
    harnesses[name] = dir ? { skillsDir: dir } : {};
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

  const profiles = () => info()?.profiles ?? [];
  const activeProfile = () => profiles().find((p) => p.profile === profile()) ?? undefined;
  const known = () => info()?.knownHarnesses ?? [];
  const isKnown = (id: string) => known().some((h) => h.id === id);
  const harnessEntries = () => Object.entries(draft().harnesses ?? {});
  const customHarnesses = () => harnessEntries().filter(([id]) => !isKnown(id));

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

  const setSkillsDir = (id: string, value: string) =>
    setDraft((d) => {
      const harnesses = { ...(d.harnesses ?? {}) };
      const dir = value.trim();
      harnesses[id] = dir ? { skillsDir: value } : {};
      return { ...d, harnesses };
    });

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
                  each enabled harness.
                </div>

                <Card>
                  <CardHeader
                    title="Harnesses"
                    description="Agent tools that read skills. Enable one to link the skills into its directory."
                  />
                  <div class="divide-y">
                    <For each={known()}>
                      {(h) => {
                        const settings = () => draft().harnesses?.[h.id];
                        return (
                          <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-4 py-2">
                            <label class="flex w-44 shrink-0 items-center gap-2 text-[13px]">
                              <input
                                type="checkbox"
                                checked={enabled(h.id)}
                                onChange={(e) => toggleHarness(h.id, e.currentTarget.checked)}
                                class="size-3.5 accent-primary"
                              />
                              <span class="font-mono text-[12px]">{h.id}</span>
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
                        );
                      }}
                    </For>
                    <For each={customHarnesses()}>
                      {([id, settings]) => (
                        <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-4 py-2">
                          <div class="flex w-44 shrink-0 items-center gap-2 text-[13px]">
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
                            <div class="flex items-center gap-3 text-[12px]">
                              <span class="w-44 shrink-0 font-mono">{h.id}</span>
                              <span class="selectable min-w-0 flex-1 truncate font-mono text-muted-foreground">
                                {h.skillsDir}
                              </span>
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
