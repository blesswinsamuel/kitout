import { ArrowRight, CheckCircle2, GitBranch, TriangleAlert } from "lucide-react";
import { PageHeader, StatusStrip } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import type { Action, Overview, Plan, RepoStatus } from "@/lib/api";
import type { View } from "@/lib/routes";

export function OverviewView({
  overview,
  plan,
  repo,
  go,
}: {
  overview: Overview | undefined;
  plan: Plan | undefined;
  repo: RepoStatus | null;
  go: (v: View) => void;
}) {
  const actions: Action[] = plan
    ? [...plan.items, ...plan.packages, ...plan.macos].map((i) => i.action)
    : [];
  const count = (a: Action) => actions.filter((x) => x === a).length;
  const pending = actions.filter((x) => x !== "ok").length;
  const conflicts = count("conflict");

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Overview" subtitle={overview?.repo}>
        {pending > 0 && (
          <Button size="sm" onClick={() => go("changes")}>
            Review {pending} change{pending === 1 ? "" : "s"}
            <ArrowRight className="size-3.5" />
          </Button>
        )}
      </PageHeader>

      <div className="flex-1 overflow-y-auto">
        <div className="mx-auto w-full max-w-5xl space-y-4 p-4 sm:p-5">
          {/* Actionable status callout */}
          {pending > 0 ? (
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-primary/30 bg-primary/5 px-4 py-3">
              <div className="flex min-w-0 items-start gap-2.5">
                {conflicts > 0 ? (
                  <TriangleAlert className="mt-0.5 size-4 shrink-0 text-conflict" />
                ) : (
                  <span className="mt-1.5 size-2 shrink-0 rounded-full bg-primary" />
                )}
                <div className="min-w-0">
                  <div className="text-sm font-medium">
                    {pending} change{pending === 1 ? "" : "s"} waiting to be applied
                  </div>
                  <div className="text-xs text-muted-foreground">
                    {conflicts > 0
                      ? `${conflicts} need a decision before they can be applied.`
                      : "Review the diff in Changes, then apply."}
                  </div>
                </div>
              </div>
              <Button size="sm" onClick={() => go("changes")}>
                Review changes
                <ArrowRight className="size-3.5" />
              </Button>
            </div>
          ) : (
            <div className="flex items-center gap-2.5 rounded-lg border bg-card px-4 py-2.5 text-xs">
              <CheckCircle2 className="size-4 shrink-0 text-success-foreground" />
              <span className="font-medium">This machine matches the repo.</span>
              <span className="text-muted-foreground">
                No pending file, package, or macOS changes.
              </span>
            </div>
          )}

          {/* Compact workbench status strip */}
          <StatusStrip
            items={[
              {
                label: "Managed files",
                value: overview?.fileCount ?? 0,
                onClick: () => go("files"),
              },
              {
                label: "Up to date",
                value: count("ok"),
                tone: "text-success-foreground",
                onClick: () => go("changes"),
              },
              {
                label: "Pending",
                value: pending,
                tone: pending > 0 ? "text-warning-foreground" : undefined,
                onClick: () => go("changes"),
              },
              {
                label: "Conflicts",
                value: conflicts,
                tone: conflicts > 0 ? "text-conflict" : undefined,
                onClick: () => go("changes"),
              },
            ]}
          />

          <div className="grid gap-4 md:grid-cols-2">
            <Card className="gap-0 py-0">
              <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
                <CardTitle className="text-sm">This machine</CardTitle>
                <CardDescription className="text-xs">
                  Profiles merge in order; later ones win.
                </CardDescription>
              </CardHeader>
              <CardContent className="space-y-2.5 p-4 text-xs">
                <div className="flex items-center gap-2">
                  <span className="w-16 shrink-0 text-muted-foreground">Host</span>
                  <span className="font-mono font-medium">{overview?.host}</span>
                </div>
                <div className="flex items-start gap-2">
                  <span className="w-16 shrink-0 pt-0.5 text-muted-foreground">Profiles</span>
                  <div className="flex flex-wrap items-center gap-1">
                    {(overview?.profiles ?? []).map((p, idx) => (
                      <span key={p} className="inline-flex items-center gap-1">
                        {idx > 0 && <ArrowRight className="size-3 text-muted-foreground" />}
                        <Badge variant="secondary" className="font-mono text-[11px]">
                          {p}
                        </Badge>
                      </span>
                    ))}
                  </div>
                </div>
                {repo?.isGit && (
                  <div className="flex items-center gap-2">
                    <span className="w-16 shrink-0 text-muted-foreground">Git</span>
                    <button
                      type="button"
                      onClick={() => go("repo")}
                      className="inline-flex items-center gap-1.5 font-mono text-xs text-foreground hover:text-primary hover:underline"
                    >
                      <GitBranch className="size-3.5 text-muted-foreground" />
                      <span>{repo.detached ? "detached HEAD" : (repo.branch ?? "HEAD")}</span>
                      {repo.changes.length > 0 && (
                        <span className="text-warning-foreground">
                          · {repo.changes.length} dirty
                        </span>
                      )}
                    </button>
                  </div>
                )}
              </CardContent>
            </Card>

            <Card className="gap-0 py-0">
              <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
                <CardTitle className="text-sm">Hosts in this repo</CardTitle>
                <CardDescription className="text-xs">
                  Every host declared in kitout.yaml.
                </CardDescription>
              </CardHeader>
              <div className="divide-y">
                {(overview?.hosts ?? []).map((h) => (
                  <div
                    key={h.name}
                    className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1 px-4 py-2.5 text-xs"
                  >
                    <div className="flex items-center gap-2">
                      <span className="font-mono font-medium">{h.name}</span>
                      {h.name === overview?.host && (
                        <Badge className="h-4.5 px-1.5 text-[10px]">this machine</Badge>
                      )}
                    </div>
                    <span className="truncate font-mono text-[11px] text-muted-foreground">
                      {h.profiles.join(" → ")}
                    </span>
                  </div>
                ))}
              </div>
            </Card>
          </div>
        </div>
      </div>
    </div>
  );
}
