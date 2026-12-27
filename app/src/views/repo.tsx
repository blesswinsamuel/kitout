import { GitBranch, RefreshCcw } from "lucide-react";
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
import type { ChangeKind, RepoChange, RepoStatus } from "@/lib/api";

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
  const branchLabel = status
    ? status.detached
      ? "detached HEAD"
      : (status.branch ?? "unknown branch")
    : undefined;

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Repo" subtitle={branchLabel}>
        <Button size="sm" variant="outline" onClick={onRefresh} disabled={loading}>
          <RefreshCcw className={loading ? "size-3.5 animate-spin" : "size-3.5"} />
          <span className="max-sm:hidden">Refresh</span>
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
          <div className="mx-auto w-full max-w-5xl space-y-6 p-4 sm:p-6">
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
                  Ahead and behind are compared with the remote-tracking ref from the last fetch;
                  kitout does not fetch automatically. Edits made in this app are committed as
                  kitout&apos;s own commits when the file was clean beforehand.
                </CardDescription>
              </CardHeader>
              {status.changes.length === 0 ? (
                <div className="border-t px-6 py-8 text-center text-sm text-muted-foreground">
                  Clean — no uncommitted changes.
                </div>
              ) : (
                <div className="border-t">
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead className="pl-6">Path</TableHead>
                        <TableHead>Change</TableHead>
                        <TableHead className="pr-6 max-sm:hidden">State</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {status.changes.map((change) => (
                        <TableRow key={change.path}>
                          <TableCell className="pl-6 font-mono text-xs break-all">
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
                          <TableCell className="pr-6 text-muted-foreground max-sm:hidden">
                            {stageLabel(change)}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </div>
              )}
            </Card>
          </div>
        </div>
      ) : null}
    </div>
  );
}
