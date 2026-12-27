import { StatusStrip } from "@/components/page";
import { ToneBadge } from "@/components/tone-badge";
import { Card, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { isDefaultFor, sortedProviderIds } from "@/lib/agents";
import { HostEntries, HostProviders } from "./shared";
import { useAgents } from "./state";

export function OverviewTab() {
  const a = useAgents();
  const activeHarnesses = a.info?.activeHarnesses ?? [];

  return (
    <div className="h-full overflow-y-auto p-4 sm:p-6">
      <div className="mx-auto max-w-5xl space-y-6">
        <StatusStrip
          items={[
            {
              label: "Active harnesses",
              value: activeHarnesses.length,
              hint: `${a.enabledCount} enabled in ${a.activeProfile?.profile ?? ""}`,
              onClick: () => a.setTab("harnesses"),
            },
            {
              label: "Providers",
              value: a.providerIds.length,
              hint: `in ${a.activeProfile?.profile ?? ""}`,
              onClick: () => a.setTab("providers"),
            },
            {
              label: "Skills linked",
              value: a.linkedSkills.length,
              hint: `of ${a.allSkills.length} in source`,
              onClick: () => a.setTab("skills"),
            },
            {
              label: "Upstream skills",
              value: a.pinnedSkills.length,
              hint: "pinned in kitout.lock",
              onClick: () => a.setTab("skills"),
            },
          ]}
        />

        <Card className="overflow-hidden pb-0">
          <CardHeader>
            <CardTitle>On this host</CardTitle>
            <CardDescription>
              Effective harnesses after all of this host&apos;s profiles are merged, with what is on
              disk.
            </CardDescription>
          </CardHeader>
          {activeHarnesses.length === 0 ? (
            <div className="border-t p-6 text-sm text-muted-foreground">
              No harness is enabled on this host yet. Enable one in Harnesses.
            </div>
          ) : (
            <>
              <div className="divide-y border-t">
                {activeHarnesses.map((h) => {
                  const pids = sortedProviderIds(h.providers);
                  return (
                    <div key={h.id} className="space-y-3 p-6 text-sm">
                      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                        <span className="font-medium">{h.label}</span>
                        <span className="font-mono text-xs text-muted-foreground">{h.id}</span>
                        <span className="ml-auto truncate font-mono text-xs text-muted-foreground">
                          {h.skillsDir}
                        </span>
                      </div>
                      <div className="grid gap-x-6 gap-y-4 md:grid-cols-2">
                        <div className="space-y-2">
                          <div className="text-xs font-medium text-muted-foreground">
                            Configured providers
                          </div>
                          {pids.length === 0 ? (
                            <div className="text-muted-foreground">
                              None configured in the repo.
                            </div>
                          ) : (
                            <div className="flex flex-wrap gap-1.5">
                              {pids.map((pid) => {
                                const isDefault = isDefaultFor(h.providers, h.default, pid);
                                const provider = h.providers[pid];
                                const title =
                                  [
                                    isDefault ? "Default provider" : null,
                                    ...Object.entries(provider?.slots ?? {}).map(
                                      ([slot, model]) => `${slot}: ${model}`,
                                    ),
                                    ...Object.entries(provider?.agents ?? {}).map(
                                      ([agent, model]) => `agent ${agent}: ${model}`,
                                    ),
                                    ...(provider?.fallbacks?.length
                                      ? [`fallbacks: ${provider.fallbacks.join(", ")}`]
                                      : []),
                                  ]
                                    .filter(Boolean)
                                    .join(" · ") || undefined;
                                return (
                                  <ToneBadge
                                    key={pid}
                                    tone={isDefault ? "success" : "neutral"}
                                    title={title}
                                  >
                                    {a.providerLabel(pid)}
                                    {provider?.model ? ` · ${provider.model}` : ""}
                                    {isDefault ? " · default" : ""}
                                  </ToneBadge>
                                );
                              })}
                            </div>
                          )}
                        </div>
                        <div className="space-y-2">
                          <div className="text-xs font-medium text-muted-foreground">
                            Skills directory
                          </div>
                          <HostEntries entries={h.entries} />
                        </div>
                        {h.existingProviders.length > 0 && (
                          <div className="space-y-2 md:col-span-2">
                            <div className="text-xs font-medium text-muted-foreground">
                              Provider config on disk
                            </div>
                            <HostProviders
                              providers={h.existingProviders}
                              fallback=""
                              idClass="w-44"
                            />
                          </div>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
              <div className="border-t px-6 py-3 text-xs text-muted-foreground">
                Applying in Changes links the selected skills into each harness and merges provider
                settings into their config files. Managed entries were written by kitout; unmanaged
                entries are left alone; conflicts ask before replacing.
              </div>
            </>
          )}
        </Card>
      </div>
    </div>
  );
}
