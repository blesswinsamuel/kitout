import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { RefreshCcw, Stethoscope } from "lucide-react";
import { ErrorState, LoadingState, PageHeader, StatusStrip } from "@/components/page";
import { ToneBadge, type Tone } from "@/components/tone-badge";
import { Button } from "@/components/ui/button";
import { Card, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { api, errorMessage, type CheckLevel, type DoctorCheck } from "@/lib/api";

const levelMeta: Record<CheckLevel, { label: string; tone: Tone }> = {
  ok: { label: "ok", tone: "success" },
  warn: { label: "warn", tone: "warning" },
  error: { label: "error", tone: "danger" },
};

const categoryOrder = ["tools", "secrets", "repo", "files", "plan"];
const categoryLabels: Record<string, string> = {
  tools: "Prerequisites",
  secrets: "Secrets",
  repo: "Repository",
  files: "Files & symlinks",
  plan: "Plan",
};

export function DoctorView() {
  const doctorQuery = useQuery({
    queryKey: ["doctor"],
    queryFn: () => api.doctor(),
  });

  const report = doctorQuery.data;

  const grouped = useMemo(() => {
    const map = new Map<string, DoctorCheck[]>();
    for (const check of report?.checks ?? []) {
      const list = map.get(check.category) ?? [];
      list.push(check);
      map.set(check.category, list);
    }
    return [...map.entries()].sort(([a], [b]) => {
      const ia = categoryOrder.indexOf(a);
      const ib = categoryOrder.indexOf(b);
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
    });
  }, [report]);

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Doctor"
        subtitle={
          report
            ? report.errorCount > 0
              ? `${report.errorCount} error${report.errorCount === 1 ? "" : "s"}`
              : report.warnCount > 0
                ? `${report.warnCount} warning${report.warnCount === 1 ? "" : "s"}`
                : "healthy"
            : undefined
        }
      >
        <Button
          size="sm"
          variant="outline"
          onClick={() => void doctorQuery.refetch()}
          disabled={doctorQuery.isFetching}
        >
          <RefreshCcw className={doctorQuery.isFetching ? "animate-spin" : undefined} />
          <span className="max-sm:hidden">Run again</span>
        </Button>
      </PageHeader>

      {doctorQuery.isError ? (
        <ErrorState
          icon={<Stethoscope />}
          title="Could not run checks"
          message={errorMessage(doctorQuery.error)}
          action={
            <Button variant="outline" onClick={() => void doctorQuery.refetch()}>
              Try again
            </Button>
          }
        />
      ) : doctorQuery.isLoading ? (
        <LoadingState label="Running health checks…" />
      ) : report ? (
        <div className="flex-1 overflow-y-auto">
          <div className="mx-auto w-full max-w-4xl space-y-4 p-4">
            <StatusStrip
              items={[
                { label: "Total checks", value: report.checks.length },
                {
                  label: "Passing",
                  value: report.okCount,
                  tone: "text-success-foreground",
                },
                {
                  label: "Warnings",
                  value: report.warnCount,
                  tone: report.warnCount > 0 ? "text-warning-foreground" : undefined,
                },
                {
                  label: "Errors",
                  value: report.errorCount,
                  tone: report.errorCount > 0 ? "text-destructive" : undefined,
                },
              ]}
            />

            <div className="space-y-4">
              {grouped.map(([category, checks]) => (
                <Card key={category} className="overflow-hidden pb-0">
                  <CardHeader>
                    <CardTitle>{categoryLabels[category] ?? category}</CardTitle>
                    <CardDescription>
                      {checks.length} check{checks.length === 1 ? "" : "s"}
                    </CardDescription>
                  </CardHeader>
                  <div className="divide-y border-t">
                    {checks.map((check) => {
                      const meta = levelMeta[check.level];
                      return (
                        <div
                          key={`${check.category}:${check.name}`}
                          className="flex flex-wrap items-start justify-between gap-2 px-4 py-2.5 text-xs"
                        >
                          <div className="min-w-0 flex-1 space-y-0.5">
                            <div className="font-medium">{check.name}</div>
                            <div className="break-words text-muted-foreground">
                              {check.message}
                            </div>
                          </div>
                          <ToneBadge tone={meta.tone}>{meta.label}</ToneBadge>
                        </div>
                      );
                    })}
                  </div>
                </Card>
              ))}
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}
