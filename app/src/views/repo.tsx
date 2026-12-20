import { ArrowDown, ArrowUp, GitBranch, RefreshCcw } from "lucide-solid";
import { For, Show } from "solid-js";
import { EmptyState, ErrorState, LoadingState, PageHeader } from "../components/page";
import { StatCard } from "../components/stat-card";
import { ToneBadge, type Tone } from "../components/tone-badge";
import { Button } from "../components/ui/button";
import { Card, CardDescription, CardHeader, CardTitle } from "../components/ui/card";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "../components/ui/table";
import type { ChangeKind, RepoChange, RepoStatus } from "../lib/api";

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

export function RepoView(props: {
  status: RepoStatus | null;
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
}) {
  const branchLabel = () => {
    const status = props.status;
    if (!status) return undefined;
    if (status.detached) return "detached HEAD";
    return status.branch ?? "unknown branch";
  };

  return (
    <div class="flex h-full flex-col">
      <PageHeader title="Repo" subtitle={branchLabel()}>
        <Button size="sm" variant="outline" onClick={props.onRefresh} disabled={props.loading}>
          <RefreshCcw class={props.loading ? "animate-spin" : ""} />
          Refresh
        </Button>
      </PageHeader>
      <Show when={props.error}>
        {(error) => (
          <ErrorState
            icon={<GitBranch />}
            title="Could not read git status"
            message={error()}
            action={
              <Button variant="outline" onClick={props.onRefresh}>
                Try again
              </Button>
            }
          />
        )}
      </Show>
      <Show when={!props.status && !props.error && props.loading}>
        <LoadingState label="Reading git status…" />
      </Show>
      <Show when={props.status}>
        {(status) => (
          <Show
            when={status().isGit}
            fallback={
              <EmptyState icon={<GitBranch />} title="Not a git repository">
                This repo folder is not its own git repository, so there is no branch or sync
                state to show.
              </EmptyState>
            }
          >
            <div class="flex-1 overflow-y-auto">
              <div class="mx-auto w-full max-w-5xl space-y-4 p-4 sm:p-5">
                <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
                  <StatCard
                    label="Branch"
                    value={branchLabel() ?? ""}
                    hint={status().upstream ? `tracks ${status().upstream}` : "no upstream"}
                    icon={<GitBranch />}
                  />
                  <StatCard
                    label="Ahead"
                    value={status().ahead}
                    hint="commits to push"
                    tone={status().ahead > 0 ? "text-warning-foreground" : undefined}
                    icon={<ArrowUp />}
                  />
                  <StatCard
                    label="Behind"
                    value={status().behind}
                    hint="commits to pull"
                    tone={status().behind > 0 ? "text-warning-foreground" : undefined}
                    icon={<ArrowDown />}
                  />
                  <StatCard
                    label="Uncommitted"
                    value={status().changes.length}
                    hint="changed paths"
                    tone={status().changes.length > 0 ? "text-warning-foreground" : undefined}
                  />
                </div>

                <Card class="gap-0">
                  <CardHeader class="border-b">
                    <CardTitle>Working tree</CardTitle>
                    <CardDescription>
                      Ahead and behind are compared with the remote-tracking ref from the last
                      fetch; kitout does not fetch. Edits made in this app are committed as
                      kitout's own commits when the file was clean beforehand.
                    </CardDescription>
                  </CardHeader>
                  <Show
                    when={status().changes.length > 0}
                    fallback={
                      <div class="px-4 py-6 text-center text-sm text-muted-foreground">
                        Clean — no uncommitted changes.
                      </div>
                    }
                  >
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>Path</TableHead>
                          <TableHead>Change</TableHead>
                          <TableHead>State</TableHead>
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        <For each={status().changes}>
                          {(change) => (
                            <TableRow>
                              <TableCell class="selectable font-mono text-xs break-all">
                                {change.path}
                              </TableCell>
                              <TableCell>
                                <ToneBadge tone={kindTones[change.kind]}>
                                  {kindLabels[change.kind]}
                                </ToneBadge>
                              </TableCell>
                              <TableCell class="text-muted-foreground">
                                {stageLabel(change)}
                              </TableCell>
                            </TableRow>
                          )}
                        </For>
                      </TableBody>
                    </Table>
                  </Show>
                </Card>
              </div>
            </div>
          </Show>
        )}
      </Show>
    </div>
  );
}
