import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronLeft, History, RefreshCcw, RotateCcw } from "lucide-react";
import { toast } from "sonner";
import { DiffView } from "@/components/diff-view";
import { EmptyState, ErrorState, LoadingState, PageHeader } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { api, errorMessage, type BackupEntry, type BackupSnapshot } from "@/lib/api";
import { cn } from "@/lib/utils";

function formatSnapshot(snapshot: BackupSnapshot): string {
  if (!snapshot.timestamp) return snapshot.id;
  const date = new Date(snapshot.timestamp * 1000);
  if (Number.isNaN(date.getTime())) return snapshot.id;
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function formatBytes(size: number): string {
  if (size < 1024) return `${size} B`;
  if (size < 1024 * 1024) return `${(size / 1024).toFixed(1)} KB`;
  return `${(size / (1024 * 1024)).toFixed(1)} MB`;
}

export function BackupsView() {
  const queryClient = useQueryClient();
  const backupsQuery = useQuery({
    queryKey: ["backups"],
    queryFn: () => api.backups(),
  });

  const [selected, setSelected] = useState<{ snapshot: BackupSnapshot; entry: BackupEntry } | null>(
    null,
  );
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [restoring, setRestoring] = useState(false);

  const snapshots = backupsQuery.data ?? [];
  const totalFiles = snapshots.reduce((sum, s) => sum + s.entries.length, 0);

  const active =
    selected ??
    (snapshots[0]?.entries[0] ? { snapshot: snapshots[0], entry: snapshots[0].entries[0] } : null);

  const diffQuery = useQuery({
    queryKey: ["backupDiff", active?.snapshot.id, active?.entry.path],
    queryFn: () => api.backupDiff(active!.snapshot.id, active!.entry.path),
    enabled: Boolean(active),
  });

  const restore = async () => {
    if (!active) return;
    setRestoring(true);
    try {
      const target = await api.restoreBackup(active.snapshot.id, active.entry.path);
      setConfirmOpen(false);
      toast.success(`Restored ${target}. Previous live file was saved as a new backup.`);
      void backupsQuery.refetch();
      void diffQuery.refetch();
      void queryClient.invalidateQueries({ queryKey: ["repoData"] });
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setRestoring(false);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Backups"
        subtitle={
          snapshots.length > 0
            ? `${snapshots.length} snapshot${snapshots.length === 1 ? "" : "s"} · ${totalFiles} file${totalFiles === 1 ? "" : "s"}`
            : undefined
        }
      >
        <Button
          size="sm"
          variant="outline"
          onClick={() => void backupsQuery.refetch()}
          disabled={backupsQuery.isFetching}
        >
          <RefreshCcw className={backupsQuery.isFetching ? "animate-spin" : undefined} />
          <span className="max-sm:hidden">Refresh</span>
        </Button>
      </PageHeader>

      {backupsQuery.isError ? (
        <ErrorState
          icon={<History />}
          title="Could not read backups"
          message={errorMessage(backupsQuery.error)}
          action={
            <Button variant="outline" onClick={() => void backupsQuery.refetch()}>
              Try again
            </Button>
          }
        />
      ) : backupsQuery.isLoading ? (
        <LoadingState label="Reading backups…" />
      ) : snapshots.length === 0 ? (
        <EmptyState icon={<History />} title="No backups yet">
          When you overwrite a conflicting file during apply, kitout saves the previous version
          here so you can inspect and restore it later.
        </EmptyState>
      ) : (
        <div className="flex min-h-0 flex-1">
          <div
            className={cn(
              "w-72 shrink-0 overflow-y-auto border-r py-2 max-md:w-full max-md:border-r-0",
              selected && "max-md:hidden",
            )}
          >
            {snapshots.map((snapshot) => (
              <div key={snapshot.id}>
                <div className="sticky top-0 z-10 flex items-center justify-between gap-2 bg-background/95 px-3 pt-2 pb-1 text-xs font-medium text-muted-foreground backdrop-blur">
                  <span className="truncate">{formatSnapshot(snapshot)}</span>
                  {snapshot.id.endsWith("-restore") && <Badge variant="secondary">pre-restore</Badge>}
                </div>
                <div className="space-y-0.5 px-2">
                  {snapshot.entries.map((entry) => {
                    const isActive =
                      active?.snapshot.id === snapshot.id && active?.entry.path === entry.path;
                    return (
                      <button
                        key={`${snapshot.id}:${entry.path}`}
                        type="button"
                        onClick={() => setSelected({ snapshot, entry })}
                        className={cn(
                          "flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-xs transition-colors",
                          isActive
                            ? "bg-accent font-medium text-accent-foreground"
                            : "hover:bg-accent/60",
                        )}
                      >
                        <span className="min-w-0 flex-1 truncate font-mono">{entry.target}</span>
                        <span className="shrink-0 tabular-nums text-muted-foreground">
                          {formatBytes(entry.size)}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>
            ))}
          </div>

          <div className={cn("min-w-0 flex-1 overflow-y-auto", !selected && "max-md:hidden")}>
            {active && (
              <div className="space-y-4 p-4">
                <Button
                  variant="ghost"
                  size="sm"
                  className="-ml-2 md:hidden"
                  onClick={() => setSelected(null)}
                >
                  <ChevronLeft /> All backups
                </Button>

                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0 space-y-0.5">
                    <div className="font-mono text-sm font-medium break-all">
                      {active.entry.target}
                    </div>
                    <div className="text-xs text-muted-foreground">
                      Snapshot <span className="font-mono">{active.snapshot.id}</span> ·{" "}
                      {formatBytes(active.entry.size)}
                    </div>
                  </div>
                  <Button size="sm" onClick={() => setConfirmOpen(true)}>
                    <RotateCcw /> Restore file
                  </Button>
                </div>

                {diffQuery.isLoading ? (
                  <LoadingState label="Computing diff…" className="py-12" />
                ) : diffQuery.isError ? (
                  <div className="rounded-lg border border-destructive/30 bg-destructive/5 p-4 text-xs text-destructive">
                    {errorMessage(diffQuery.error)}
                  </div>
                ) : diffQuery.data?.diff ? (
                  <DiffView diff={diffQuery.data.diff} />
                ) : (
                  <div className="rounded-lg border border-dashed px-4 py-6 text-center text-xs text-muted-foreground">
                    Live file matches this backup (or no text diff is available).
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      )}

      <Dialog open={confirmOpen} onOpenChange={(open) => !restoring && setConfirmOpen(open)}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Restore backed-up file?</DialogTitle>
            <DialogDescription>
              Restores <span className="font-mono">{active?.entry.target}</span> from snapshot{" "}
              <span className="font-mono">{active?.snapshot.id}</span>. Whatever is currently on
              disk is saved to a new backup snapshot first.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button
              size="sm"
              variant="outline"
              disabled={restoring}
              onClick={() => setConfirmOpen(false)}
            >
              Cancel
            </Button>
            <Button size="sm" disabled={restoring} onClick={() => void restore()}>
              {restoring ? "Restoring…" : "Restore"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
