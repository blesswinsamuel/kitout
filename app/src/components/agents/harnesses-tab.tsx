import { useMemo, useState } from "react";
import { FileCode2, Plus, Trash2 } from "lucide-react";
import { OptionSelect } from "@/components/option-select";
import { SearchableCombobox } from "@/components/searchable-combobox";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";
import { api, errorMessage, type CatalogModel, type HarnessPreviewFile } from "@/lib/api";
import { cn } from "@/lib/utils";
import {
  Field,
  HarnessListItem,
  HostEntries,
  HostProviders,
  Toggle,
} from "./shared";
import { useAgents } from "./state";

function ModelCombobox({
  harnessId,
  providerId,
  field,
  value,
  models,
  placeholder,
  title,
  className,
  onChange,
}: {
  harnessId: string;
  providerId: string;
  field: string;
  value: string;
  models: CatalogModel[];
  placeholder?: string;
  title?: string;
  className?: string;
  onChange: (value: string) => void;
}) {
  const options = useMemo(
    () => models.map((m) => ({ value: m.id, label: m.name, hint: m.id })),
    [models],
  );
  return (
    <SearchableCombobox
      value={value}
      onChange={onChange}
      options={options}
      placeholder={
        placeholder ??
        (models.length > 0 ? `Model (${models.length} available)` : "Model (optional)")
      }
      searchPlaceholder="Search models or type custom id…"
      ariaLabel={`${harnessId} ${providerId} ${field}`}
      title={title}
      className={cn("min-w-36 flex-1 sm:max-w-72", className)}
    />
  );
}

function AgentModelsEditor({
  harnessId,
  providerId,
  path,
  agents,
  models,
  onChange,
  onAdd,
  onRemove,
}: {
  harnessId: string;
  providerId: string;
  path: string;
  agents: Record<string, string>;
  models: CatalogModel[];
  onChange: (agent: string, value: string) => void;
  onAdd: (agent: string) => void;
  onRemove: (agent: string) => void;
}) {
  const [newAgent, setNewAgent] = useState("");
  const entries = Object.entries(agents).sort(([a], [b]) => a.localeCompare(b));
  const trimmed = newAgent.trim();
  const validNewAgent = Boolean(trimmed && !/\s/.test(trimmed) && agents[trimmed] === undefined);

  const add = () => {
    if (!validNewAgent) return;
    onAdd(trimmed);
    setNewAgent("");
  };

  return (
    <div className="w-full space-y-2 border-t pt-2.5 sm:pl-6">
      <div className="text-xs font-medium text-muted-foreground">Per-agent models</div>
      {entries.length > 0 && (
        <div className="grid gap-2 sm:grid-cols-2">
          {entries.map(([agent, model]) => (
            <div key={agent} className="flex items-center gap-1.5">
              <span className="w-20 shrink-0 truncate text-xs text-muted-foreground" title={agent}>
                {agent}
              </span>
              <ModelCombobox
                harnessId={harnessId}
                providerId={providerId}
                field={`${agent} agent model`}
                value={model}
                models={models}
                title={`${path.replace("{name}", agent)}: model override for agent ${agent}`}
                className="min-w-0 sm:max-w-none"
                onChange={(val) => onChange(agent, val)}
              />
              <Button
                size="icon-sm"
                variant="ghost"
                className="shrink-0"
                aria-label={`Remove ${agent} model override`}
                onClick={() => onRemove(agent)}
              >
                <Trash2 />
              </Button>
            </div>
          ))}
        </div>
      )}
      <div className="flex flex-wrap items-center gap-1.5">
        <Input
          value={newAgent}
          onChange={(e) => setNewAgent(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && validNewAgent) add();
          }}
          placeholder="Agent id"
          aria-label={`${harnessId} ${providerId} new agent id`}
          className="max-w-44 font-mono"
        />
        <Button size="sm" variant="outline" disabled={!validNewAgent} onClick={add}>
          <Plus /> Add agent
        </Button>
      </div>
    </div>
  );
}

function FallbacksEditor({
  harnessId,
  providerId,
  path,
  fallbacks,
  models,
  canAdd,
  onChange,
}: {
  harnessId: string;
  providerId: string;
  path: string;
  fallbacks: string[];
  models: CatalogModel[];
  canAdd: boolean;
  onChange: (fallbacks: string[]) => void;
}) {
  const update = (index: number, value: string) => {
    const next = [...fallbacks];
    next[index] = value;
    onChange(next);
  };

  return (
    <div className="w-full space-y-2 border-t pt-2.5 sm:pl-6">
      <div className="text-xs font-medium text-muted-foreground">Fallback models</div>
      {fallbacks.map((fallback, index) => (
        <div key={index} className="flex items-center gap-1.5">
          <span className="w-8 shrink-0 text-xs text-muted-foreground">#{index + 1}</span>
          <ModelCombobox
            harnessId={harnessId}
            providerId={providerId}
            field={`fallback ${index + 1}`}
            value={fallback}
            models={models}
            title={`${path}[${index}]: fallback model tried after the default model`}
            className="min-w-0 sm:max-w-none"
            onChange={(val) => update(index, val)}
          />
          <Button
            size="icon-sm"
            variant="ghost"
            className="shrink-0"
            aria-label={`Remove fallback ${index + 1}`}
            onClick={() => onChange(fallbacks.filter((_, i) => i !== index))}
          >
            <Trash2 />
          </Button>
        </div>
      ))}
      <Button
        size="sm"
        variant="outline"
        disabled={!canAdd}
        title={canAdd ? undefined : "Set a default model first"}
        onClick={() => onChange([...fallbacks, ""])}
      >
        <Plus className="size-3.5" /> Add fallback
      </Button>
    </div>
  );
}

export function HarnessesTab() {
  const a = useAgents();
  const [previewOpen, setPreviewOpen] = useState(false);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewFiles, setPreviewFiles] = useState<HarnessPreviewFile[]>([]);
  const [previewError, setPreviewError] = useState<string | null>(null);

  const openPreview = async (harnessId: string) => {
    setPreviewOpen(true);
    setPreviewLoading(true);
    setPreviewError(null);
    setPreviewFiles([]);
    try {
      setPreviewFiles(await api.previewHarness(harnessId));
    } catch (e) {
      setPreviewError(errorMessage(e));
    } finally {
      setPreviewLoading(false);
    }
  };

  const id = a.selectedHarness;
  const knownEntry = id ? a.knownById.get(id) : undefined;
  const settings = id ? a.draft.harnesses?.[id] : undefined;
  const active = id ? a.info?.activeHarnesses.find((h) => h.id === id) : undefined;
  const configuredIds = id ? a.harnessProviderIds(id) : [];
  const isDefault = (pid: string) =>
    (settings?.default ?? (configuredIds.length === 1 ? configuredIds[0] : "")) === pid;
  const availableProviders = id
    ? a.providerOptions().filter((pid) => !settings?.providers?.[pid])
    : [];

  return (
    <div className="flex h-full min-h-0 flex-col md:flex-row">
      <aside className="hidden w-60 shrink-0 flex-col border-r md:flex">
        <div className="flex items-center justify-between gap-2 border-b px-3 py-2">
          <span className="text-xs font-medium text-muted-foreground">Harnesses</span>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => a.setAddHarnessOpen(true)}
        >
          <Plus /> Custom
        </Button>
        </div>
        <div className="flex-1 space-y-3 overflow-y-auto p-1.5">
          <div className="space-y-0.5">
            <div className="px-2.5 pt-1 pb-0.5 text-xs font-medium text-muted-foreground">
              Built-in
            </div>
            {a.known.map((h) => (
              <HarnessListItem
                key={h.id}
                id={h.id}
                label={h.label}
                selected={a.selectedHarness === h.id}
                enabled={a.enabled(h.id)}
                onSelect={() => a.setSelectedHarness(h.id)}
                onToggle={(on) => a.toggleHarness(h.id, on)}
              />
            ))}
          </div>
          {a.customHarnessIds.length > 0 && (
            <div className="space-y-0.5">
              <div className="px-2.5 pt-1 pb-0.5 text-xs font-medium text-muted-foreground">
                Custom
              </div>
              {a.customHarnessIds.map((cid) => (
                <HarnessListItem
                  key={cid}
                  id={cid}
                  label={cid}
                  selected={a.selectedHarness === cid}
                  enabled={a.enabled(cid)}
                  onSelect={() => a.setSelectedHarness(cid)}
                  onToggle={(on) => a.toggleHarness(cid, on)}
                />
              ))}
            </div>
          )}
        </div>
      </aside>

      {/* Mobile harness selector */}
      <div className="flex items-center gap-2 border-b p-3 md:hidden">
        <OptionSelect
          value={a.selectedHarness}
          onChange={(next) => a.setSelectedHarness(next)}
          ariaLabel="Harness"
          options={a.allHarnessIds.map((hid) => ({
            value: hid,
            label: `${a.knownById.get(hid)?.label ?? hid}${a.enabled(hid) ? "" : " (disabled)"}`,
          }))}
          className="min-w-0 flex-1"
        />
        <Button
          size="sm"
          variant="outline"
          onClick={() => a.setAddHarnessOpen(true)}
          aria-label="Add custom harness"
        >
          <Plus className="size-3.5" />
        </Button>
      </div>

      <section className="min-w-0 flex-1 overflow-y-auto">
        {!id ? (
          <div className="p-6 text-xs text-muted-foreground">
            Select a harness to configure it.
          </div>
        ) : (
          <div className="mx-auto max-w-3xl space-y-5 p-4">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h2 className="text-base font-semibold tracking-tight">
                    {knownEntry?.label ?? id}
                  </h2>
                  {!knownEntry && <Badge variant="secondary">custom</Badge>}
                </div>
                <div className="font-mono text-xs text-muted-foreground">{id}</div>
              </div>
              <div className="flex items-center gap-2">
                {active && (knownEntry?.providerConfig || knownEntry?.mcpConfig) && (
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => void openPreview(id)}
                    title="Preview merged config keys (secrets redacted)"
                  >
                    <FileCode2 /> Preview
                  </Button>
                )}
                <label className="flex items-center gap-2 text-xs">
                  <span className="text-muted-foreground">
                    {a.enabled(id) ? "Enabled" : "Disabled"}
                  </span>
                  <Toggle
                    checked={a.enabled(id)}
                    onChange={(on) => a.toggleHarness(id, on)}
                    label={`Enable ${knownEntry?.label ?? id}`}
                  />
                </label>
                {!knownEntry && (
                  <Button
                    size="icon-sm"
                    variant="ghost"
                    aria-label={`Remove ${id}`}
                    title="Remove custom harness"
                    onClick={() => a.removeHarness(id)}
                  >
                    <Trash2 />
                  </Button>
                )}
              </div>
            </div>

            {!a.enabled(id) ? (
              <div className="rounded-lg border bg-muted/30 px-4 py-3 text-xs">
                <div>
                  This harness is disabled for the profile{" "}
                  <span className="font-mono">{a.activeProfile?.profile}</span>.
                </div>
                <div className="mt-0.5 text-muted-foreground">
                  Enable it to link skills into its directory
                  {knownEntry?.providerConfig
                    ? " and merge provider settings into its config file."
                    : "."}
                </div>
                <div className="pt-2.5">
                  <Button size="sm" variant="outline" onClick={() => a.toggleHarness(id, true)}>
                    <Plus className="size-3.5" /> Enable {knownEntry?.label ?? id}
                  </Button>
                </div>
              </div>
            ) : (
              <>
                <section className="space-y-2">
                  <h3 className="text-sm font-medium">Skills</h3>
                  <Field
                    label="Skills directory"
                    hint={
                      knownEntry?.defaultSkillsDir ? (
                        <>
                          Leave empty to use the default{" "}
                          <span className="font-mono">{knownEntry.defaultSkillsDir}</span>.
                        </>
                      ) : (
                        "Required for a custom harness: a ~/… or absolute path."
                      )
                    }
                  >
                    <Input
                      value={settings?.skillsDir ?? ""}
                      onChange={(e) => a.setSkillsDir(id, e.target.value)}
                      placeholder={knownEntry?.defaultSkillsDir ?? "~/.my-agent/skills"}
                      aria-label={`${id} skills directory`}
                      className="font-mono"
                    />
                  </Field>
                </section>

                {!knownEntry?.providerConfig ? (
                  <section className="space-y-2">
                    <h3 className="text-sm font-medium">Providers</h3>
                    <div className="rounded-md border bg-muted/30 px-3 py-2 text-xs text-muted-foreground">
                      Skills only — kitout does not write provider config for this harness.
                    </div>
                  </section>
                ) : (
                  <section className="space-y-3">
                    <div>
                      <h3 className="text-sm font-medium">Providers</h3>
                      <div className="text-xs text-muted-foreground">
                        Merged into <span className="font-mono">{knownEntry.providerConfig}</span>.
                        A provider&apos;s model is the harness default when that provider is the
                        default; slots, per-agent models and fallbacks refine it.
                      </div>
                    </div>

                    {configuredIds.length > 0 && (
                      <RadioGroup
                        value={
                          settings?.default ??
                          (configuredIds.length === 1 ? configuredIds[0] : "")
                        }
                        onValueChange={(pid) => a.setHarnessDefault(id, pid)}
                        className="space-y-2"
                      >
                        {configuredIds.map((pid) => {
                          const models = a.modelsFor(pid);
                          const hp = settings?.providers?.[pid];
                          return (
                            <div
                              key={pid}
                              className="flex flex-wrap items-center gap-2 rounded-lg border bg-card px-3 py-2.5"
                            >
                              {knownEntry.multiProvider && (
                                <RadioGroupItem
                                  value={pid}
                                  aria-label={`${id}: default provider ${pid}`}
                                  title="Default provider"
                                />
                              )}
                              <span
                                className="min-w-32 max-w-56 flex-1 truncate text-xs font-medium"
                                title={pid}
                              >
                                {a.providerLabel(pid)}
                              </span>
                              <ModelCombobox
                                harnessId={id}
                                providerId={pid}
                                field="default model"
                                value={hp?.model ?? ""}
                                models={models}
                                placeholder={
                                  models.length > 0
                                    ? `Default model (${models.length} available)`
                                    : "Default model (optional)"
                                }
                                title="Default model used when this provider is the harness's default"
                                onChange={(val) => a.setHarnessModel(id, pid, val)}
                              />
                              <Button
                                size="icon-sm"
                                variant="ghost"
                                className="shrink-0"
                                aria-label={`Remove ${pid} from ${id}`}
                                onClick={() => a.removeHarnessProvider(id, pid)}
                              >
                                <Trash2 />
                              </Button>

                              {knownEntry.modelSlots.length > 0 && (
                                <div className="grid w-full gap-2 border-t pt-2.5 sm:grid-cols-2 sm:pl-6">
                                  {knownEntry.modelSlots.map((slot) => (
                                    <div key={slot.key} className="flex items-center gap-1.5">
                                      <span className="w-16 shrink-0 text-xs text-muted-foreground">
                                        {slot.label}
                                      </span>
                                      <ModelCombobox
                                        harnessId={id}
                                        providerId={pid}
                                        field={`${slot.key} slot model`}
                                        value={hp?.slots?.[slot.key] ?? ""}
                                        models={models}
                                        title={`${slot.target}: model used for the ${slot.label} slot`}
                                        className="min-w-0 sm:max-w-none"
                                        onChange={(val) =>
                                          a.setHarnessSlot(id, pid, slot.key, val)
                                        }
                                      />
                                    </div>
                                  ))}
                                </div>
                              )}

                              {knownEntry.agentModelPath && (
                                <AgentModelsEditor
                                  harnessId={id}
                                  providerId={pid}
                                  path={knownEntry.agentModelPath}
                                  agents={hp?.agents ?? {}}
                                  models={models}
                                  onChange={(agent, val) => a.setHarnessAgent(id, pid, agent, val)}
                                  onAdd={(agent) => a.addHarnessAgent(id, pid, agent)}
                                  onRemove={(agent) => a.removeHarnessAgent(id, pid, agent)}
                                />
                              )}

                              {isDefault(pid) && knownEntry.fallbacksPath && (
                                <FallbacksEditor
                                  harnessId={id}
                                  providerId={pid}
                                  path={knownEntry.fallbacksPath}
                                  fallbacks={hp?.fallbacks ?? []}
                                  models={models}
                                  canAdd={Boolean(hp?.model)}
                                  onChange={(fallbacks) =>
                                    a.setHarnessFallbacks(id, pid, fallbacks)
                                  }
                                />
                              )}
                            </div>
                          );
                        })}
                      </RadioGroup>
                    )}

                    {knownEntry.multiProvider || configuredIds.length === 0 ? (
                      <div className="flex flex-wrap items-center gap-2">
                        {availableProviders.length > 0 ? (
                          <OptionSelect
                            value={null}
                            placeholder="Add provider…"
                            onChange={(pid) => a.addHarnessProvider(id, pid)}
                            ariaLabel={`${id} add provider`}
                            options={availableProviders.map((pid) => ({
                              value: pid,
                              label: a.providerLabel(pid),
                            }))}
                            className="w-auto min-w-44 sm:max-w-64"
                          />
                        ) : (
                          <span className="text-xs text-muted-foreground">
                            {a.providerIds.length === 0 ? (
                              <>
                                No providers defined yet.{" "}
                                <button
                                  type="button"
                                  className="text-primary underline-offset-2 hover:underline"
                                  onClick={() => a.setTab("providers")}
                                >
                                  Add one in Providers
                                </button>
                                .
                              </>
                            ) : (
                              "All providers are configured for this harness."
                            )}
                          </span>
                        )}
                        {configuredIds.length > 0 && knownEntry.multiProvider && (
                          <span className="text-xs text-muted-foreground">
                            The selected radio marks the default provider.
                          </span>
                        )}
                      </div>
                    ) : (
                      <div className="text-xs text-muted-foreground">
                        {knownEntry.label} supports one provider.
                      </div>
                    )}
                  </section>
                )}

                {active ? (
                  <section className="space-y-3 border-t pt-4">
                    <div>
                      <h3 className="text-sm font-medium">On this host</h3>
                      <div className="text-xs text-muted-foreground">
                        After merging all of this host&apos;s profiles.
                      </div>
                    </div>
                    <div className="grid gap-4 md:grid-cols-2">
                      <div className="space-y-1.5">
                        <div className="text-xs font-medium text-muted-foreground">
                          Skills directory
                        </div>
                        <div className="truncate font-mono text-xs text-muted-foreground">
                          {active.skillsDir}
                        </div>
                        <HostEntries entries={active.entries} />
                      </div>
                      <div className="space-y-1.5">
                        <div className="text-xs font-medium text-muted-foreground">
                          Provider config on disk
                        </div>
                        <HostProviders
                          providers={active.existingProviders}
                          fallback="No providers found in the harness config."
                          idClass="w-36"
                        />
                      </div>
                    </div>
                    <div className="text-xs text-muted-foreground">
                      Managed entries are linked by kitout; unmanaged entries are left alone;
                      conflicts ask before replacing when you apply in Changes.
                    </div>
                  </section>
                ) : (
                  <p className="text-xs text-muted-foreground">
                    Save and refresh to see what this harness has on disk.
                  </p>
                )}
              </>
            )}
          </div>
        )}
      </section>

      <Dialog open={previewOpen} onOpenChange={setPreviewOpen}>
        <DialogContent className="sm:max-w-2xl">
          <DialogHeader>
            <DialogTitle>
              Config preview · {id ? (knownEntry?.label ?? id) : ""}
            </DialogTitle>
            <DialogDescription>
              Saved keys kitout merges into this harness&apos;s config files. Secret refs stay
              redacted as placeholders.
            </DialogDescription>
          </DialogHeader>
          <div className="max-h-[65vh] space-y-4 overflow-y-auto">
            {previewLoading ? (
              <div className="py-6 text-center text-xs text-muted-foreground">
                Rendering preview…
              </div>
            ) : previewError ? (
              <div className="rounded-md border border-destructive/25 bg-destructive/10 p-3 text-xs text-destructive">
                {previewError}
              </div>
            ) : previewFiles.length === 0 ? (
              <div className="py-6 text-center text-xs text-muted-foreground">
                No merged config files for this harness yet. Save your changes first.
              </div>
            ) : (
              previewFiles.map((file) => (
                <div key={file.target} className="space-y-1.5">
                  <div className="flex items-center justify-between gap-2 text-xs">
                    <span className="font-mono font-medium">{file.target}</span>
                    <Badge variant="secondary">{file.format}</Badge>
                  </div>
                  <pre className="overflow-x-auto rounded-md border bg-muted/40 p-3 font-mono text-xs leading-5">
                    {file.content}
                  </pre>
                </div>
              ))
            )}
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}
