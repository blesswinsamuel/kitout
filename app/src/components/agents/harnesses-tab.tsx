import { Plus, Trash2 } from "lucide-solid";
import { createSignal, For, Show } from "solid-js";
import type { CatalogModel } from "../../lib/api";
import { cn } from "../../lib/utils";
import { OptionSelect } from "../option-select";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import {
  Combobox,
  ComboboxContent,
  ComboboxInput,
  ComboboxItem,
} from "../ui/combobox";
import { Input } from "../ui/input";
import { RadioGroup, RadioGroupItem } from "../ui/radio-group";
import {
  ComboboxValueSync,
  Field,
  HarnessListItem,
  HostEntries,
  HostProviders,
  Toggle,
} from "./shared";
import { useAgents } from "./state";

function ModelCombobox(props: {
  harnessId: string;
  providerId: string;
  field: string;
  value: string;
  models: CatalogModel[];
  placeholder?: string;
  title?: string;
  inputClass?: string;
  onChange: (value: string) => void;
}) {
  const selected = () => props.models.find((model) => model.id === props.value);
  return (
    <Combobox<CatalogModel>
      noResetInputOnBlur
      options={props.models}
      optionValue={(model) => model.id}
      optionTextValue={(model) => `${model.name} ${model.id}`}
      optionLabel={(model) => model.id}
      value={selected() ?? null}
      onChange={(model) => props.onChange(model?.id ?? "")}
      onInputChange={(value) => props.onChange(value)}
      itemComponent={(itemProps) => (
        <ComboboxItem item={itemProps.item}>
          <span class="truncate">{itemProps.item.rawValue.name}</span>
          <span class="font-mono text-xs text-muted-foreground">
            {itemProps.item.rawValue.id}
          </span>
        </ComboboxItem>
      )}
    >
      <ComboboxValueSync value={props.value} />
      <ComboboxInput
        placeholder={
          props.placeholder ??
          (props.models.length > 0
            ? `Model (${props.models.length} available)`
            : "Model (optional)")
        }
        aria-label={`${props.harnessId} ${props.providerId} ${props.field}`}
        title={props.title}
        class={cn("min-w-36 flex-1 font-mono sm:max-w-72", props.inputClass)}
      />
      <ComboboxContent />
    </Combobox>
  );
}

function AgentModelsEditor(props: {
  harnessId: string;
  providerId: string;
  path: string;
  agents: Record<string, string>;
  models: CatalogModel[];
  onChange: (agent: string, value: string) => void;
  onAdd: (agent: string) => void;
  onRemove: (agent: string) => void;
}) {
  const [newAgent, setNewAgent] = createSignal("");
  const entries = () =>
    Object.entries(props.agents).sort(([a], [b]) => a.localeCompare(b));
  const validNewAgent = () => {
    const name = newAgent().trim();
    return name !== "" && !/\s/.test(name) && props.agents[name] === undefined;
  };
  const add = () => {
    if (!validNewAgent()) return;
    props.onAdd(newAgent().trim());
    setNewAgent("");
  };
  return (
    <div class="w-full space-y-2 border-t pt-2 sm:pl-6">
      <div class="text-xs font-medium text-muted-foreground">Per-agent models</div>
      <Show when={entries().length > 0}>
        <div class="grid gap-2 sm:grid-cols-2">
          <For each={entries()}>
            {([agent, model]) => (
              <div class="flex items-center gap-1.5">
                <span
                  class="w-20 shrink-0 truncate text-xs text-muted-foreground"
                  title={agent}
                >
                  {agent}
                </span>
                <ModelCombobox
                  harnessId={props.harnessId}
                  providerId={props.providerId}
                  field={`${agent} agent model`}
                  value={model}
                  models={props.models}
                  title={`${props.path.replace("{name}", agent)}: model override for agent ${agent}`}
                  inputClass="min-w-0 sm:max-w-none"
                  onChange={(value) => props.onChange(agent, value)}
                />
                <Button
                  size="icon"
                  variant="ghost"
                  aria-label={`Remove ${agent} model override`}
                  onClick={() => props.onRemove(agent)}
                >
                  <Trash2 />
                </Button>
              </div>
            )}
          </For>
        </div>
      </Show>
      <div class="flex flex-wrap items-center gap-1.5">
        <Input
          value={newAgent()}
          onInput={(e) => setNewAgent(e.currentTarget.value)}
          placeholder="Agent id"
          aria-label={`${props.harnessId} ${props.providerId} new agent id`}
          class="max-w-40 font-mono"
        />
        <Button size="sm" variant="outline" disabled={!validNewAgent()} onClick={add}>
          <Plus /> Add agent
        </Button>
      </div>
    </div>
  );
}

function FallbacksEditor(props: {
  harnessId: string;
  providerId: string;
  path: string;
  fallbacks: string[];
  models: CatalogModel[];
  canAdd: boolean;
  onChange: (fallbacks: string[]) => void;
}) {
  const update = (index: number, value: string) => {
    const next = [...props.fallbacks];
    next[index] = value;
    props.onChange(next);
  };
  return (
    <div class="w-full space-y-2 border-t pt-2 sm:pl-6">
      <div class="text-xs font-medium text-muted-foreground">Fallback models</div>
      <For each={props.fallbacks}>
        {(fallback, index) => (
          <div class="flex items-center gap-1.5">
            <span class="w-8 shrink-0 text-xs text-muted-foreground">#{index() + 1}</span>
            <ModelCombobox
              harnessId={props.harnessId}
              providerId={props.providerId}
              field={`fallback ${index() + 1}`}
              value={fallback}
              models={props.models}
              title={`${props.path}[${index()}]: fallback model tried after the default model`}
              inputClass="min-w-0 sm:max-w-none"
              onChange={(value) => update(index(), value)}
            />
            <Button
              size="icon"
              variant="ghost"
              aria-label={`Remove fallback ${index() + 1}`}
              onClick={() => props.onChange(props.fallbacks.filter((_, i) => i !== index()))}
            >
              <Trash2 />
            </Button>
          </div>
        )}
      </For>
      <Button
        size="sm"
        variant="outline"
        disabled={!props.canAdd}
        title={props.canAdd ? undefined : "Set a default model first"}
        onClick={() => props.onChange([...props.fallbacks, ""])}
      >
        <Plus /> Add fallback
      </Button>
    </div>
  );
}

export function HarnessesTab() {
  const a = useAgents();

  return (
    <div class="flex h-full min-h-0 flex-col md:flex-row">
      <aside class="hidden w-60 shrink-0 flex-col border-r md:flex">
        <div class="flex items-center justify-between gap-2 border-b px-3 py-2">
          <span class="text-xs font-medium text-muted-foreground">Harnesses</span>
          <Button size="sm" variant="ghost" onClick={() => a.setAddHarnessOpen(true)}>
            <Plus /> Custom
          </Button>
        </div>
        <div class="flex-1 space-y-3 overflow-y-auto p-1.5">
          <div class="space-y-0.5">
            <div class="px-2 pt-1 pb-0.5 text-xs font-medium text-muted-foreground">
              Built-in
            </div>
            <For each={a.known()}>
              {(h) => (
                <HarnessListItem
                  id={h.id}
                  label={h.label}
                  selected={a.selectedHarness() === h.id}
                  enabled={a.enabled(h.id)}
                  onSelect={() => a.setSelectedHarness(h.id)}
                  onToggle={(on) => a.toggleHarness(h.id, on)}
                />
              )}
            </For>
          </div>
          <Show when={a.customHarnessIds().length > 0}>
            <div class="space-y-0.5">
              <div class="px-2 pt-1 pb-0.5 text-xs font-medium text-muted-foreground">
                Custom
              </div>
              <For each={a.customHarnessIds()}>
                {(id) => (
                  <HarnessListItem
                    id={id}
                    label={id}
                    selected={a.selectedHarness() === id}
                    enabled={a.enabled(id)}
                    onSelect={() => a.setSelectedHarness(id)}
                    onToggle={(on) => a.toggleHarness(id, on)}
                  />
                )}
              </For>
            </div>
          </Show>
        </div>
      </aside>

      <div class="flex items-center gap-2 border-b p-3 md:hidden">
        <OptionSelect
          value={a.selectedHarness()}
          onChange={(id) => a.setSelectedHarness(id)}
          ariaLabel="Harness"
          options={a.allHarnessIds().map((id) => ({
            value: id,
            label: `${a.knownById().get(id)?.label ?? id}${a.enabled(id) ? "" : " (disabled)"}`,
          }))}
          class="min-w-0 flex-1"
        />
        <Button
          size="sm"
          variant="outline"
          onClick={() => a.setAddHarnessOpen(true)}
          aria-label="Add custom harness"
        >
          <Plus />
        </Button>
      </div>

      <section class="min-w-0 flex-1 overflow-y-auto">
        <Show
          when={a.selectedHarness()}
          fallback={
            <div class="p-6 text-xs text-muted-foreground">Select a harness to configure it.</div>
          }
        >
          {(id) => {
            const knownEntry = () => a.knownById().get(id());
            const settings = () => a.draft().harnesses?.[id()];
            const active = () => a.info()?.activeHarnesses.find((h) => h.id === id());
            const configuredIds = () => a.harnessProviderIds(id());
            const isDefault = (pid: string) =>
              (settings()?.default ??
                (configuredIds().length === 1 ? configuredIds()[0] : "")) === pid;
            const availableProviders = () =>
              a.providerOptions().filter((pid) => !settings()?.providers?.[pid]);
            return (
              <div class="mx-auto max-w-3xl space-y-6 p-4 sm:p-5">
                <div class="flex flex-wrap items-start justify-between gap-3">
                  <div class="min-w-0">
                    <div class="flex flex-wrap items-center gap-2">
                      <h2 class="text-base font-semibold">{knownEntry()?.label ?? id()}</h2>
                      <Show when={!knownEntry()}>
                        <Badge variant="secondary">custom</Badge>
                      </Show>
                    </div>
                    <div class="font-mono text-xs text-muted-foreground">{id()}</div>
                  </div>
                  <div class="flex items-center gap-2">
                    <label class="flex items-center gap-2 text-xs">
                      <span class="text-muted-foreground">
                        {a.enabled(id()) ? "Enabled" : "Disabled"}
                      </span>
                      <Toggle
                        checked={a.enabled(id())}
                        onChange={(on) => a.toggleHarness(id(), on)}
                        label={`Enable ${knownEntry()?.label ?? id()}`}
                      />
                    </label>
                    <Show when={!knownEntry()}>
                      <Button
                        size="icon"
                        variant="ghost"
                        aria-label={`Remove ${id()}`}
                        title="Remove custom harness"
                        onClick={() => a.removeHarness(id())}
                      >
                        <Trash2 />
                      </Button>
                    </Show>
                  </div>
                </div>

                <Show
                  when={a.enabled(id())}
                  fallback={
                    <div class="rounded-md border bg-muted/30 px-3 py-2.5">
                      <div class="text-xs">
                        This harness is disabled for the profile{" "}
                        <span class="font-mono">{a.activeProfile()?.profile}</span>.
                      </div>
                      <div class="mt-0.5 text-xs text-muted-foreground">
                        Enable it to link skills into its directory
                        {knownEntry()?.providerConfig
                          ? " and merge provider settings into its config file."
                          : "."}
                      </div>
                      <div class="pt-2">
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() => a.toggleHarness(id(), true)}
                        >
                          <Plus /> Enable {knownEntry()?.label ?? id()}
                        </Button>
                      </div>
                    </div>
                  }
                >
                  <section class="space-y-2">
                    <h3 class="text-sm font-medium">Skills</h3>
                    <Field
                      label="Skills directory"
                      hint={
                        knownEntry()?.defaultSkillsDir ? (
                          <>
                            Leave empty to use the default{" "}
                            <span class="font-mono">{knownEntry()!.defaultSkillsDir}</span>.
                          </>
                        ) : (
                          "Required for a custom harness: a ~/… or absolute path."
                        )
                      }
                    >
                      <Input
                        value={settings()?.skillsDir ?? ""}
                        onInput={(e) => a.setSkillsDir(id(), e.currentTarget.value)}
                        placeholder={knownEntry()?.defaultSkillsDir ?? "~/.my-agent/skills"}
                        aria-label={`${id()} skills directory`}
                        class="font-mono"
                      />
                    </Field>
                  </section>

                  <Show
                    when={knownEntry()?.providerConfig}
                    fallback={
                      <section class="space-y-2">
                        <h3 class="text-sm font-medium">Providers</h3>
                        <div class="rounded-md border bg-muted/30 px-3 py-2 text-xs text-muted-foreground">
                          Skills only — kitout does not write provider config for this harness.
                        </div>
                      </section>
                    }
                  >
                    {(configPath) => (
                      <section class="space-y-3">
                        <div>
                          <h3 class="text-sm font-medium">Providers</h3>
                          <div class="text-xs text-muted-foreground">
                            Merged into{" "}
                            <span class="selectable font-mono">{configPath()}</span>. A
                            provider's model is the harness default when that provider is the
                            default; slots, per-agent models and fallbacks refine it.
                          </div>
                        </div>
                        <Show when={configuredIds().length > 0}>
                          <RadioGroup
                            value={
                              settings()?.default ??
                              (configuredIds().length === 1 ? configuredIds()[0] : "")
                            }
                            onChange={(pid) => a.setHarnessDefault(id(), pid)}
                            class="space-y-2"
                          >
                            <For each={configuredIds()}>
                              {(pid) => (
                                <div class="flex flex-wrap items-center gap-2 rounded-md border bg-background px-2.5 py-2">
                                  <Show when={knownEntry()?.multiProvider}>
                                    <RadioGroupItem
                                      value={pid}
                                      aria-label={`${id()}: default provider ${pid}`}
                                      title="Default provider"
                                    />
                                  </Show>
                                  <span
                                    class="min-w-32 max-w-56 flex-1 truncate text-xs"
                                    title={pid}
                                  >
                                    {a.providerLabel(pid)}
                                  </span>
                                  <ModelCombobox
                                    harnessId={id()}
                                    providerId={pid}
                                    field="default model"
                                    value={settings()?.providers?.[pid]?.model ?? ""}
                                    models={a.modelsFor(pid)}
                                    placeholder={
                                      a.modelsFor(pid).length > 0
                                        ? `Default model (${a.modelsFor(pid).length} available)`
                                        : "Default model (optional)"
                                    }
                                    title="Default model used when this provider is the harness's default"
                                    onChange={(value) => a.setHarnessModel(id(), pid, value)}
                                  />
                                  <Button
                                    size="icon"
                                    variant="ghost"
                                    aria-label={`Remove ${pid} from ${id()}`}
                                    onClick={() => a.removeHarnessProvider(id(), pid)}
                                  >
                                    <Trash2 />
                                  </Button>
                                  <Show when={(knownEntry()?.modelSlots ?? []).length > 0}>
                                    <div class="grid w-full gap-2 border-t pt-2 sm:grid-cols-2 sm:pl-6">
                                      <For each={knownEntry()?.modelSlots ?? []}>
                                        {(slot) => (
                                          <div class="flex items-center gap-1.5">
                                            <span class="w-16 shrink-0 text-xs text-muted-foreground">
                                              {slot.label}
                                            </span>
                                            <ModelCombobox
                                              harnessId={id()}
                                              providerId={pid}
                                              field={`${slot.key} slot model`}
                                              value={
                                                settings()?.providers?.[pid]?.slots?.[slot.key] ?? ""
                                              }
                                              models={a.modelsFor(pid)}
                                              title={`${slot.target}: model used for the ${slot.label} slot`}
                                              inputClass="min-w-0 sm:max-w-none"
                                              onChange={(value) =>
                                                a.setHarnessSlot(id(), pid, slot.key, value)
                                              }
                                            />
                                          </div>
                                        )}
                                      </For>
                                    </div>
                                  </Show>
                                  <Show when={knownEntry()?.agentModelPath}>
                                    {(path) => (
                                      <AgentModelsEditor
                                        harnessId={id()}
                                        providerId={pid}
                                        path={path()}
                                        agents={settings()?.providers?.[pid]?.agents ?? {}}
                                        models={a.modelsFor(pid)}
                                        onChange={(agent, value) =>
                                          a.setHarnessAgent(id(), pid, agent, value)
                                        }
                                        onAdd={(agent) => a.addHarnessAgent(id(), pid, agent)}
                                        onRemove={(agent) =>
                                          a.removeHarnessAgent(id(), pid, agent)
                                        }
                                      />
                                    )}
                                  </Show>
                                  <Show
                                    when={
                                      isDefault(pid)
                                        ? knownEntry()?.fallbacksPath
                                        : undefined
                                    }
                                  >
                                    {(path) => (
                                      <FallbacksEditor
                                        harnessId={id()}
                                        providerId={pid}
                                        path={path()}
                                        fallbacks={settings()?.providers?.[pid]?.fallbacks ?? []}
                                        models={a.modelsFor(pid)}
                                        canAdd={!!settings()?.providers?.[pid]?.model}
                                        onChange={(fallbacks) =>
                                          a.setHarnessFallbacks(id(), pid, fallbacks)
                                        }
                                      />
                                    )}
                                  </Show>
                                </div>
                              )}
                            </For>
                          </RadioGroup>
                        </Show>
                        <Show
                          when={knownEntry()?.multiProvider || configuredIds().length === 0}
                          fallback={
                            <div class="text-xs text-muted-foreground">
                              {knownEntry()?.label} supports one provider.
                            </div>
                          }
                        >
                          <div class="flex flex-wrap items-center gap-2">
                            <Show
                              when={availableProviders().length > 0}
                              fallback={
                                <span class="text-xs text-muted-foreground">
                                  <Show
                                    when={a.providerIds().length === 0}
                                    fallback="All providers are configured for this harness."
                                  >
                                    No providers defined yet.{" "}
                                    <button
                                      type="button"
                                      class="text-primary underline-offset-2 hover:underline"
                                      onClick={() => a.setTab("providers")}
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
                                onChange={(pid) => a.addHarnessProvider(id(), pid)}
                                ariaLabel={`${id()} add provider`}
                                options={availableProviders().map((pid) => ({
                                  value: pid,
                                  label: a.providerLabel(pid),
                                }))}
                                class="w-auto min-w-40 sm:max-w-64"
                              />
                            </Show>
                            <Show
                              when={configuredIds().length > 0 && knownEntry()?.multiProvider}
                            >
                              <span class="text-xs text-muted-foreground">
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
                          <h3 class="text-sm font-medium">On this host</h3>
                          <div class="text-xs text-muted-foreground">
                            After merging all of this host's profiles.
                          </div>
                        </div>
                        <div class="grid gap-4 md:grid-cols-2">
                          <div class="space-y-1.5">
                            <div class="text-xs font-medium text-muted-foreground">
                              Skills directory
                            </div>
                            <div class="selectable truncate font-mono text-xs text-muted-foreground">
                              {host().skillsDir}
                            </div>
                            <HostEntries entries={host().entries} />
                          </div>
                          <div class="space-y-1.5">
                            <div class="text-xs font-medium text-muted-foreground">
                              Provider config on disk
                            </div>
                            <HostProviders
                              providers={host().existingProviders}
                              fallback="No providers found in the harness config."
                              idClass="w-36"
                            />
                          </div>
                        </div>
                        <div class="text-xs text-muted-foreground">
                          Managed entries are linked by kitout; unmanaged entries are left alone;
                          conflicts ask before replacing when you apply in Changes.
                        </div>
                      </section>
                    )}
                  </Show>
                  <Show when={a.enabled(id()) && !active()}>
                    <p class="text-xs text-muted-foreground">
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
  );
}
