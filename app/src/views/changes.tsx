import { useEffect, useMemo, useState } from "react";
import { CheckCircle2, ChevronLeft, RotateCw } from "lucide-react";
import { ActionBadge, ActionIcon } from "@/components/action";
import { ApplyErrorBanner } from "@/components/apply-log";
import { DiffView } from "@/components/diff-view";
import { EmptyState, PageHeader } from "@/components/page";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  errorMessage,
  type Action,
  type ApplyLayer,
  type Mode,
  type Plan,
  type Resolution,
} from "@/lib/api";
import { jobs, useJobs } from "@/lib/jobs";
import { cn } from "@/lib/utils";

const order: Action[] = ["conflict", "create", "update", "remove", "blocked"];
const groupLabel: Record<Action, string> = {
  conflict: "Needs a decision",
  create: "New",
  update: "Changed",
  remove: "To remove",
  blocked: "Blocked",
  ok: "Up to date",
};

const resolutionOptions: readonly (readonly [Resolution, string, string])[] = [
  ["overwrite", "Overwrite", "Back up the file on disk, then write the repo version."],
  ["adopt", "Adopt", "Copy the file on disk into the repo, then manage it."],
  ["skip", "Skip", "Leave it alone for now."],
];

interface Change {
  id: string;
  action: Action;
  title: string;
  identifier: string | null;
  section: "file" | "package" | "macOS";
  kind: string;
  source: string | null;
  mode: Mode | null;
  profile: string | null;
  reason: string | null;
  diff: string | null;
  canAdopt: boolean;
  resolvable: boolean;
}

function changesOf(plan: Plan | undefined): Change[] {
  if (!plan) return [];
  return [
    ...plan.items.map((i) => ({
      id: i.id,
      action: i.action,
      title: i.target,
      identifier: null,
      section: "file" as const,
      kind: i.mode ?? "file",
      source: i.source,
      mode: i.mode,
      profile: i.profile,
      reason: i.reason,
      diff: i.diff,
      canAdopt: i.canAdopt,
      resolvable: true,
    })),
    ...plan.packages.map((i) => ({
      id: i.id,
      action: i.action,
      title: i.displayName ?? (i.version ? `${i.name}@${i.version}` : i.name),
      identifier: i.displayName ? i.name : null,
      section: "package" as const,
      kind: i.kind,
      source: null,
      mode: null,
      profile: i.profile,
      reason: i.reason,
      diff: null,
      canAdopt: false,
      resolvable: false,
    })),
    ...plan.macos.map((i) => ({
      id: i.id,
      action: i.action,
      title: i.target,
      identifier: null,
      section: "macOS" as const,
      kind: i.kind,
      source: null,
      mode: null,
      profile: null,
      reason: i.reason,
      diff: i.diff,
      canAdopt: false,
      resolvable: false,
    })),
  ];
}

const sectionToLayer: Record<Change["section"], ApplyLayer> = {
  file: "files",
  package: "packages",
  macOS: "macos",
};

const allLayers: { id: ApplyLayer; label: string }[] = [
  { id: "files", label: "Files" },
  { id: "packages", label: "Packages" },
  { id: "macos", label: "macOS" },
];

export function ChangesView({
  plan,
  loading,
  onRefresh,
}: {
  plan: Plan | undefined;
  loading: boolean;
  onRefresh: () => void;
}) {
  const [selected, setSelected] = useState<string | null>(null);
  const [resolutions, setResolutions] = useState<Record<string, Resolution>>({});
  const [enabledLayers, setEnabledLayers] = useState<Record<ApplyLayer, boolean>>({
    files: true,
    packages: true,
    macos: true,
  });
  const [error, setError] = useState<string | null>(null);
  const { current: currentJob, running: jobRunning } = useJobs();
  const applying = currentJob?.status === "running" && currentJob.kind === "apply";

  const pending = useMemo(
    () =>
      changesOf(plan)
        .filter((i) => i.action !== "ok")
        .sort((a, b) => order.indexOf(a.action) - order.indexOf(b.action)),
    [plan],
  );

  const presentLayers = useMemo(
    () => allLayers.filter((l) => pending.some((i) => sectionToLayer[i.section] === l.id)),
    [pending],
  );

  const scopedPending = useMemo(
    () => pending.filter((i) => enabledLayers[sectionToLayer[i.section]]),
    [pending, enabledLayers],
  );

  const current = useMemo<Change | undefined>(
    () => scopedPending.find((i) => i.id === selected) ?? scopedPending[0],
    [scopedPending, selected],
  );

  const resolutionOf = (i: Change): Resolution => resolutions[i.id] ?? "skip";

  const applyCount = useMemo(
    () =>
      scopedPending.filter((i) =>
        i.action === "conflict" ? (resolutions[i.id] ?? "skip") !== "skip" : i.action !== "blocked",
      ).length,
    [scopedPending, resolutions],
  );

  const selectedLayerIds = useMemo(
    () => presentLayers.filter((l) => enabledLayers[l.id]).map((l) => l.id),
    [presentLayers, enabledLayers],
  );

  const isScoped = selectedLayerIds.length > 0 && selectedLayerIds.length < presentLayers.length;

  useEffect(() => {
    if (selected && !scopedPending.some((i) => i.id === selected)) {
      setSelected(null);
    }
  }, [scopedPending, selected]);

  const apply = async () => {
    setError(null);
    try {
      const done = await jobs.start({
        type: "apply",
        resolutions,
        layers: isScoped ? selectedLayerIds : [],
      });
      if (done.status === "succeeded") {
        setResolutions({});
        setSelected(null);
      }
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Changes" subtitle={`${pending.length} pending`}>
        <Button
          variant="ghost"
          size="icon"
          title="Refresh"
          onClick={onRefresh}
          disabled={loading}
        >
          <RotateCw className={cn(loading && "animate-spin")} />
        </Button>
        <Button
          size="sm"
          onClick={() => void apply()}
          disabled={applying || jobRunning || applyCount === 0}
        >
          {applying ? "Applying…" : `Apply ${applyCount} change${applyCount === 1 ? "" : "s"}`}
        </Button>
      </PageHeader>

      {error && <ApplyErrorBanner message={error} onDismiss={() => setError(null)} />}

      {pending.length === 0 ? (
        <EmptyState icon={<CheckCircle2 />} title="Everything matches the repo">
          Files, packages and macOS settings on this machine are exactly what the repo describes.
        </EmptyState>
      ) : (
        <div className="flex min-h-0 flex-1">
          <div
            className={cn(
              "w-80 shrink-0 overflow-y-auto border-r max-md:w-full max-md:border-r-0",
              selected && "max-md:hidden",
            )}
          >
            {presentLayers.length > 1 && (
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 border-b bg-muted/30 px-3 py-2 text-xs">
                {presentLayers.map((layer) => {
                  const id = `apply-layer-${layer.id}`;
                  const checked = enabledLayers[layer.id];
                  const count = pending.filter((i) => sectionToLayer[i.section] === layer.id).length;
                  return (
                    <label
                      key={layer.id}
                      htmlFor={id}
                      className="flex cursor-pointer items-center gap-1.5 select-none"
                    >
                      <Checkbox
                        id={id}
                        checked={checked}
                        onCheckedChange={(on) =>
                          setEnabledLayers((prev) => ({ ...prev, [layer.id]: on === true }))
                        }
                      />
                      <span className={cn(!checked && "text-muted-foreground")}>
                        {layer.label} ({count})
                      </span>
                    </label>
                  );
                })}
              </div>
            )}
            <div className="py-2">
              {scopedPending.length === 0 ? (
                <div className="px-4 py-6 text-center text-xs text-muted-foreground">
                  Select a layer above to review and apply its changes.
                </div>
              ) : (
                order.map((action) => {
                  const items = scopedPending.filter((i) => i.action === action);
                  if (items.length === 0) return null;
                  return (
                    <div key={action}>
                      <div className="sticky top-0 z-10 bg-background/95 px-4 pt-2 pb-1 text-xs font-medium text-muted-foreground backdrop-blur">
                        {groupLabel[action]} · {items.length}
                      </div>
                      <div className="space-y-0.5 px-2">
                        {items.map((i) => (
                          <button
                            key={i.id}
                            type="button"
                            onClick={() => setSelected(i.id)}
                            className={cn(
                              "flex w-full items-center gap-2.5 rounded-md px-2.5 py-2 text-left outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
                              current?.id === i.id
                                ? "bg-accent text-accent-foreground"
                                : "hover:bg-accent/60",
                            )}
                          >
                            <ActionIcon action={i.action} />
                            <div className="min-w-0 flex-1">
                              <div className="truncate font-mono text-xs">{i.title}</div>
                              <div className="truncate text-xs text-muted-foreground capitalize">
                                {i.action === "conflict"
                                  ? resolutionOf(i)
                                  : `${i.section} · ${i.kind}`}
                              </div>
                            </div>
                          </button>
                        ))}
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </div>

          <div className={cn("min-w-0 flex-1 overflow-y-auto", !selected && "max-md:hidden")}>
            {current && (
              <div className="space-y-4 p-4 sm:p-5">
                <Button
                  variant="ghost"
                  size="sm"
                  className="-ml-2 md:hidden"
                  onClick={() => setSelected(null)}
                >
                  <ChevronLeft className="size-4" /> All changes
                </Button>

                <div className="space-y-1.5">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-mono text-sm font-medium break-all">
                      {current.title}
                    </span>
                    <ActionBadge action={current.action} />
                  </div>
                  <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
                    <span>
                      {current.section === "file" ? "file" : current.section}{" "}
                      <span className="text-foreground">{current.kind}</span>
                    </span>
                    {current.source && (
                      <span>
                        source <span className="font-mono text-foreground">{current.source}</span>
                      </span>
                    )}
                    {current.section === "file" && current.mode === "generated" && (
                      <span>written from packages.mise</span>
                    )}
                    {current.section === "file" && current.mode === "merge" && (
                      <span>keys merged into an existing config</span>
                    )}
                    {current.identifier && (
                      <span>
                        id <span className="font-mono text-foreground">{current.identifier}</span>
                      </span>
                    )}
                    {current.profile && (
                      <span>
                        profile <span className="text-foreground">{current.profile}</span>
                      </span>
                    )}
                  </div>
                  {current.reason && <div className="text-xs">{current.reason}</div>}
                </div>

                {current.action === "conflict" && current.resolvable && (
                  <div className="space-y-2 rounded-lg border bg-card p-3.5">
                    <div className="text-xs font-medium">How should kitout handle this file?</div>
                    <Tabs
                      value={resolutionOf(current)}
                      onValueChange={(value) => {
                        const next = resolutionOptions.find(([id]) => id === value);
                        if (next) {
                          setResolutions((prev) => ({ ...prev, [current.id]: next[0] }));
                        }
                      }}
                    >
                      <TabsList>
                        {resolutionOptions.map(([value, label, hint]) => (
                          <TabsTrigger
                            key={value}
                            value={value}
                            title={hint}
                            disabled={value === "adopt" && !current.canAdopt}
                          >
                            {label}
                          </TabsTrigger>
                        ))}
                      </TabsList>
                    </Tabs>
                    <div className="text-xs text-muted-foreground">
                      {resolutionOf(current) === "overwrite"
                        ? "The current file is moved to the backups folder before writing."
                        : resolutionOf(current) === "adopt"
                          ? "The repo source is replaced with what is on disk."
                          : "Nothing happens to this file on apply."}
                    </div>
                  </div>
                )}

                {current.diff ? (
                  <DiffView diff={current.diff} />
                ) : (
                  <div className="rounded-md border border-dashed px-4 py-6 text-center text-xs text-muted-foreground">
                    {current.action === "create"
                      ? "This does not exist on the machine yet."
                      : "No text diff for this change."}
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
