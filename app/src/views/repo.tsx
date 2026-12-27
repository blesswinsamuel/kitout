import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowDownToLine, ArrowUpFromLine, DownloadCloud, GitBranch, RefreshCcw } from "lucide-react";
import { toast } from "sonner";
import { EmptyState, ErrorState, LoadingState, PageHeader, StatusStrip } from "@/components/page";
import { ToneBadge, type Tone } from "@/components/tone-badge";
import { Button } from "@/components/ui/button";
import { Card, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { api, errorMessage, type ChangeKind, type RepoChange, type RepoStatus } from "@/lib/api";

const kindLabels: Record<ChangeKind, string> = {
  added: "added",
  modified: "modified",
  deleted: "deleted",
  renamed: "renamed",
  typeChanged: "type changed",
  untracked: "untracked",
  conflicted: "conflicted",
};

const kindTones: Record<ChangeKind, Tone> = {
  added: "success",
  modified: "warning",
  deleted: "danger",
  renamed: "primary",
  typeChanged: "neutral",
  untracked: "neutral",
  conflicted: "conflict",
};

function stageLabel(change: RepoChange): string {
  if (change.kind === "untracked") return "not staged";
  if (change.kind === "conflicted") return "conflict";
  if (change.staged && change.unstaged) return "staged + unstaged";
  return change.staged ? "staged" : "unstaged";
}

function formatCommitDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

type SyncOp = "fetch" | "pull" | "push";

export function RepoView({
  status,
  loading,
  error,
  onRefresh,
}: {
  status: RepoStatus | null;
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
}) {
  const queryClient = useQueryClient();
  const [syncing, setSyncing] = useState<SyncOp | null>(null);

  const logQuery = useQuery({
    queryKey: ["repoLog"],
    queryFn: () => api.repoLog(15),
    enabled: Boolean(status?.isGit),
  });

  const runSync = async (op: SyncOp) => {
    setSyncing(op);
    try {
      const output =
        op === "fetch"
          ? await api.repoFetch()
          : op === "pull"
            ? await api.repoPull()
            : await api.repoPush();
      const label =
        op === "fetch" ? "Fetched remote refs." : op === "pull" ? "Pulled latest commits." : "Pushed commits.";
      toast.success(output.trim() ? `${label} ${output.trim().split("\n")[0]}` : label);
      onRefresh();
      void logQuery.refetch();
      if (op === "pull") {
        void queryClient.invalidateQueries({ queryKey: ["repoData"] });
      }
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setSyncing(null);
    }
  };

  const branchLabel = status
    ? status.detached
      ? "detached HEAD"
      : (status.branch ?? "unknown branch")
    : undefined;

  const canSync = Boolean(status?.isGit && status.upstream && !status.detached);

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Repo"
        subtitle={branchLabel}
        overflow={
          status?.isGit
            ? [
                {
                  label: syncing === "fetch" ? "Fetching…" : "Fetch",
                  icon: <DownloadCloud className={syncing === "fetch" ? "animate-pulse" : undefined} />,
                  disabled: !canSync || syncing !== null,
                  onSelect: () => void runSync("fetch"),
                },
                {
                  label: syncing === "pull" ? "Pulling…" : "Pull",
                  icon: <ArrowDownToLine className={syncing === "pull" ? "animate-pulse" : undefined} />,
                  disabled: !canSync || syncing !== null || status.behind === 0,
                  onSelect: () => void runSync("pull"),
                },
                {
                  label: syncing === "push" ? "Pushing…" : "Push",
                  icon: <ArrowUpFromLine className={syncing === "push" ? "animate-pulse" : undefined} />,
                  disabled: !canSync || syncing !== null || status.ahead === 0,
                  onSelect: () => void runSync("push"),
                },
              ]
            : undefined
        }
      >
        {status?.isGit && (
          <div className="hidden items-center gap-2 sm:flex">
            <Button
              size="sm"
              variant="outline"
              disabled={!canSync || syncing !== null}
              onClick={() => void runSync("fetch")}
              title="git fetch"
            >
              <DownloadCloud className={syncing === "fetch" ? "animate-pulse" : undefined} />
              <span>{syncing === "fetch" ? "Fetching…" : "Fetch"}</span>
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={!canSync || syncing !== null || status.behind === 0}
              onClick={() => void runSync("pull")}
              title="git pull --ff-only"
            >
              <ArrowDownToLine className={syncing === "pull" ? "animate-pulse" : undefined} />
              <span>{syncing === "pull" ? "Pulling…" : "Pull"}</span>
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={!canSync || syncing !== null || status.ahead === 0}
              onClick={() => void runSync("push")}
              title="git push"
            >
              <ArrowUpFromLine className={syncing === "push" ? "animate-pulse" : undefined} />
              <span>{syncing === "push" ? "Pushing…" : "Push"}</span>
            </Button>
          </div>
        )}
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            onRefresh();
            void logQuery.refetch();
          }}
          disabled={loading}
          title="Refresh"
        >
          <RefreshCcw className={loading ? "animate-spin" : undefined} />
          <span className="max-md:hidden">Refresh</span>
        </Button>
      </PageHeader>

      {error ? (
        <ErrorState
          icon={<GitBranch />}
          title="Could not read git status"
          message={error}
          action={
            <Button variant="outline" onClick={onRefresh}>
              Try again
            </Button>
          }
        />
      ) : !status && loading ? (
        <LoadingState label="Reading git status…" />
      ) : status && !status.isGit ? (
        <EmptyState icon={<GitBranch />} title="Not a git repository">
          This repo folder is not its own git repository, so there is no branch or sync state to
          show.
        </EmptyState>
      ) : status ? (
        <div className="flex-1 overflow-y-auto">
          <div className="mx-auto w-full max-w-5xl space-y-4 p-4">
            <StatusStrip
              items={[
                {
                  label: "Branch",
                  value: branchLabel ?? "",
                  hint: status.upstream ? `tracks ${status.upstream}` : "no upstream",
                },
                {
                  label: "Ahead",
                  value: status.ahead,
                  hint: "commits to push",
                  tone: status.ahead > 0 ? "text-warning-foreground" : undefined,
                },
                {
                  label: "Behind",
                  value: status.behind,
                  hint: "commits to pull",
                  tone: status.behind > 0 ? "text-warning-foreground" : undefined,
                },
                {
                  label: "Uncommitted",
                  value: status.changes.length,
                  hint: "changed paths",
                  tone: status.changes.length > 0 ? "text-warning-foreground" : undefined,
                },
              ]}
            />

            <Card className="overflow-hidden pb-0">
              <CardHeader>
                <CardTitle>Working tree</CardTitle>
                <CardDescription>
                  Ahead and behind compare with the last fetched ref. Fetch, pull (fast-forward
                  only), and push only run when you click them.
                </CardDescription>
              </CardHeader>
              {status.changes.length === 0 ? (
                <div className="border-t px-4 py-6 text-center text-xs text-muted-foreground">
                  Clean — no uncommitted changes.
                </div>
              ) : (
                <div className="border-t">
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead className="pl-4">Path</TableHead>
                        <TableHead>Change</TableHead>
                        <TableHead className="pr-4 max-sm:hidden">State</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {status.changes.map((change) => (
                        <TableRow key={change.path}>
                          <TableCell className="pl-4 font-mono text-xs break-all">
                            {change.path}
                            <div className="mt-0.5 font-sans text-muted-foreground sm:hidden">
                              {stageLabel(change)}
                            </div>
                          </TableCell>
                          <TableCell>
                            <ToneBadge tone={kindTones[change.kind]}>
                              {kindLabels[change.kind]}
                            </ToneBadge>
                          </TableCell>
                          <TableCell className="pr-4 text-muted-foreground max-sm:hidden">
                            {stageLabel(change)}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </div>
              )}
            </Card>

            {(logQuery.data?.length ?? 0) > 0 && (
              <Card className="overflow-hidden pb-0">
                <CardHeader>
                  <CardTitle>Recent commits</CardTitle>
                  <CardDescription>Latest {logQuery.data!.length} commits on HEAD.</CardDescription>
                </CardHeader>
                <div className="divide-y border-t">
                  {logQuery.data!.map((commit) => (
                    <div
                      key={commit.hash}
                      className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5 px-4 py-2 text-xs"
                    >
                      <div className="flex min-w-0 flex-1 items-baseline gap-2">
                        <span className="shrink-0 font-mono text-muted-foreground">
                          {commit.hash}
                        </span>
                        <span className="truncate font-medium">{commit.subject}</span>
                      </div>
                      <div className="flex shrink-0 items-baseline gap-2 text-muted-foreground">
                        <span className="max-sm:hidden">{commit.author}</span>
                        <span className="tabular-nums">{formatCommitDate(commit.date)}</span>
                      </div>
                    </div>
                  ))}
                </div>
              </Card>
            )}
          </div>
        </div>
      ) : null}
    </div>
  );
}
