import { ArrowRight, CircleCheck, FileText, GitCompareArrows, TriangleAlert } from "lucide-solid";
import { For, Show } from "solid-js";
import { PageHeader } from "../components/page";
import { StatCard } from "../components/stat-card";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../components/ui/card";
import type { Action, Overview, Plan } from "../lib/api";
import type { View } from "../lib/routes";

export function OverviewView(props: {
  overview: Overview | undefined;
  plan: Plan | undefined;
  go: (v: View) => void;
}) {
  const actions = () => {
    const plan = props.plan;
    if (!plan) return [];
    return [...plan.items, ...plan.packages, ...plan.macos].map((i) => i.action);
  };
  const count = (a: Action) => actions().filter((x) => x === a).length;
  const pending = () => actions().filter((x) => x !== "ok").length;

  return (
    <div class="flex h-full flex-col">
      <PageHeader title="Overview" subtitle={props.overview?.repo} />
      <div class="flex-1 overflow-y-auto">
        <div class="mx-auto w-full max-w-5xl space-y-4 p-4 sm:p-5">
          <Show when={pending() > 0}>
            <Card class="flex-row flex-wrap items-center justify-between gap-3 bg-primary/5 px-(--card-spacing) ring-primary/30">
              <div class="min-w-0">
                <div class="font-medium">
                  {pending()} change{pending() === 1 ? "" : "s"} waiting to be applied
                </div>
                <div class="text-xs text-muted-foreground">
                  {count("conflict") > 0
                    ? `${count("conflict")} need a decision before they can be applied.`
                    : "Review the diff, then apply."}
                </div>
              </div>
              <Button onClick={() => props.go("changes")}>
                Review <ArrowRight />
              </Button>
            </Card>
          </Show>

          <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
            <StatCard
              label="Managed files"
              value={props.overview?.fileCount ?? 0}
              icon={<FileText />}
              onClick={() => props.go("files")}
            />
            <StatCard
              label="Up to date"
              value={count("ok")}
              tone="text-success-foreground"
              icon={<CircleCheck />}
              onClick={() => props.go("changes")}
            />
            <StatCard
              label="Pending"
              value={pending()}
              tone={pending() ? "text-warning-foreground" : undefined}
              icon={<GitCompareArrows />}
              onClick={() => props.go("changes")}
            />
            <StatCard
              label="Conflicts"
              value={count("conflict")}
              tone={count("conflict") ? "text-conflict" : undefined}
              icon={<TriangleAlert />}
              onClick={() => props.go("changes")}
            />
          </div>

          <div class="grid gap-4 md:grid-cols-2">
            <Card class="gap-0">
              <CardHeader class="border-b">
                <CardTitle>This machine</CardTitle>
                <CardDescription>Profiles merge in order; later ones win.</CardDescription>
              </CardHeader>
              <CardContent class="space-y-2 pt-4">
                <div class="flex items-center gap-2">
                  <span class="w-16 shrink-0 text-xs text-muted-foreground">Host</span>
                  <span class="selectable font-medium">{props.overview?.host}</span>
                </div>
                <div class="flex items-start gap-2">
                  <span class="w-16 shrink-0 pt-0.5 text-xs text-muted-foreground">Profiles</span>
                  <div class="flex flex-wrap items-center gap-1">
                    <For each={props.overview?.profiles ?? []}>
                      {(p, idx) => (
                        <>
                          <Show when={idx() > 0}>
                            <ArrowRight class="size-3 text-muted-foreground" />
                          </Show>
                          <Badge variant="secondary">{p}</Badge>
                        </>
                      )}
                    </For>
                  </div>
                </div>
              </CardContent>
            </Card>

            <Card class="gap-0">
              <CardHeader class="border-b">
                <CardTitle>Hosts in this repo</CardTitle>
                <CardDescription>Every host kitout.yaml declares.</CardDescription>
              </CardHeader>
              <div class="divide-y">
                <For each={props.overview?.hosts ?? []}>
                  {(h) => (
                    <div class="flex flex-wrap items-center justify-between gap-x-2 px-4 py-2">
                      <div class="flex items-center gap-2">
                        <span class="font-medium">{h.name}</span>
                        <Show when={h.name === props.overview?.host}>
                          <Badge>this machine</Badge>
                        </Show>
                      </div>
                      <span class="truncate text-xs text-muted-foreground">
                        {h.profiles.join(" → ")}
                      </span>
                    </div>
                  )}
                </For>
              </div>
            </Card>
          </div>
        </div>
      </div>
    </div>
  );
}
