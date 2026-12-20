import {
  CheckCircle2,
  Download,
  FileText,
  KeyRound,
} from "lucide-solid";
import { For, Show } from "solid-js";
import { isDefaultFor, sortedProviderIds } from "../../lib/agents";
import { StatCard } from "../stat-card";
import { ToneBadge } from "../tone-badge";
import { Card, CardDescription, CardHeader, CardTitle } from "../ui/card";
import { HostEntries, HostProviders } from "./shared";
import { useAgents } from "./state";

export function OverviewTab() {
  const a = useAgents();
  const activeHarnesses = () => a.info()?.activeHarnesses ?? [];

  return (
    <div class="h-full overflow-y-auto p-4 sm:p-5">
      <div class="mx-auto max-w-5xl space-y-4">
        <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
          <StatCard
            label="Active harnesses"
            value={activeHarnesses().length}
            hint={`${a.enabledCount()} enabled in ${a.activeProfile()?.profile ?? ""}`}
            icon={<CheckCircle2 />}
            onClick={() => a.setTab("harnesses")}
          />
          <StatCard
            label="Providers"
            value={a.providerIds().length}
            hint={`in ${a.activeProfile()?.profile ?? ""}`}
            icon={<KeyRound />}
            onClick={() => a.setTab("providers")}
          />
          <StatCard
            label="Skills linked"
            value={a.linkedSkills().length}
            hint={`of ${a.allSkills().length} in source`}
            icon={<FileText />}
            onClick={() => a.setTab("skills")}
          />
          <StatCard
            label="Upstream skills"
            value={a.pinnedSkills().length}
            hint="pinned in kitout.lock"
            icon={<Download />}
            onClick={() => a.setTab("skills")}
          />
        </div>

        <Card class="gap-0">
          <CardHeader class="border-b">
            <CardTitle>On this host</CardTitle>
            <CardDescription>
              Effective harnesses after all of this host's profiles are merged, with what is on disk.
            </CardDescription>
          </CardHeader>
          <Show
            when={activeHarnesses().length > 0}
            fallback={
              <div class="p-4 text-muted-foreground">
                No harness is enabled on this host yet. Enable one in Harnesses.
              </div>
            }
          >
            <div class="divide-y">
              <For each={activeHarnesses()}>
                {(h) => (
                  <div class="space-y-3 p-4">
                    <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
                      <span class="font-medium">{h.label}</span>
                      <span class="font-mono text-muted-foreground">{h.id}</span>
                      <span class="selectable ml-auto truncate font-mono text-muted-foreground">
                        {h.skillsDir}
                      </span>
                    </div>
                    <div class="grid gap-x-6 gap-y-3 md:grid-cols-2">
                      <div class="space-y-1.5">
                        <div class="font-medium text-muted-foreground">
                          Configured providers
                        </div>
                        <Show
                          when={sortedProviderIds(h.providers).length > 0}
                          fallback={
                            <div class="text-muted-foreground">
                              None configured in the repo.
                            </div>
                          }
                        >
                          <div class="flex flex-wrap gap-1.5">
                            <For each={sortedProviderIds(h.providers)}>
                              {(pid) => {
                                const isDefault = () => isDefaultFor(h.providers, h.default, pid);
                                const provider = () => h.providers[pid];
                                const title = () =>
                                  [
                                    isDefault() ? "Default provider" : null,
                                    ...Object.entries(provider()?.slots ?? {}).map(
                                      ([slot, model]) => `${slot}: ${model}`,
                                    ),
                                    ...Object.entries(provider()?.agents ?? {}).map(
                                      ([agent, model]) => `agent ${agent}: ${model}`,
                                    ),
                                    ...(provider()?.fallbacks?.length
                                      ? [`fallbacks: ${provider()!.fallbacks!.join(", ")}`]
                                      : []),
                                  ]
                                    .filter(Boolean)
                                    .join(" · ") || undefined;
                                return (
                                  <ToneBadge
                                    tone={isDefault() ? "success" : "neutral"}
                                    title={title()}
                                  >
                                    {a.providerLabel(pid)}
                                    {provider()?.model ? ` · ${provider()?.model}` : ""}
                                    {isDefault() ? " · default" : ""}
                                  </ToneBadge>
                                );
                              }}
                            </For>
                          </div>
                        </Show>
                      </div>
                      <div class="space-y-1.5">
                        <div class="font-medium text-muted-foreground">
                          Skills directory
                        </div>
                        <HostEntries entries={h.entries} />
                      </div>
                      <Show when={h.existingProviders.length > 0}>
                        <div class="space-y-1.5 md:col-span-2">
                          <div class="font-medium text-muted-foreground">
                            Provider config on disk
                          </div>
                          <HostProviders providers={h.existingProviders} fallback="" idClass="w-44" />
                        </div>
                      </Show>
                    </div>
                  </div>
                )}
              </For>
            </div>
            <div class="border-t px-4 py-2 text-muted-foreground">
              Applying in Changes links the selected skills into each harness and merges provider
              settings into their config files. Managed entries were written by kitout; unmanaged
              entries are left alone; conflicts ask before replacing.
            </div>
          </Show>
        </Card>
      </div>
    </div>
  );
}
