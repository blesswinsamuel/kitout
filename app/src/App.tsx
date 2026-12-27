import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CommandPalette } from "@/components/command-palette";
import { JobStatus } from "@/components/job-status";
import { MobileNav } from "@/components/mobile-nav";
import { ErrorState, LoadingState } from "@/components/page";
import { AppSidebar } from "@/components/sidebar";
import { Button } from "@/components/ui/button";
import { SidebarInset, SidebarProvider } from "@/components/ui/sidebar";
import { api, errorMessage, onSignedOut, session } from "@/lib/api";
import { jobs, useJobs } from "@/lib/jobs";
import { parseView, type View } from "@/lib/routes";
import { LoginView } from "@/views/login";
import { OverviewView } from "@/views/overview";

const ChangesView = lazy(() =>
  import("@/views/changes").then((m) => ({ default: m.ChangesView })),
);
const RepoView = lazy(() => import("@/views/repo").then((m) => ({ default: m.RepoView })));
const FilesView = lazy(() => import("@/views/files").then((m) => ({ default: m.FilesView })));
const PackagesView = lazy(() =>
  import("@/views/packages").then((m) => ({ default: m.PackagesView })),
);
const NixView = lazy(() => import("@/views/nix").then((m) => ({ default: m.NixView })));
const AgentsView = lazy(() =>
  import("@/views/agents").then((m) => ({ default: m.AgentsView })),
);
const SecretsView = lazy(() =>
  import("@/views/secrets").then((m) => ({ default: m.SecretsView })),
);
const BackupsView = lazy(() =>
  import("@/views/backups").then((m) => ({ default: m.BackupsView })),
);
const DoctorView = lazy(() =>
  import("@/views/doctor").then((m) => ({ default: m.DoctorView })),
);
const PlannedView = lazy(() =>
  import("@/views/planned").then((m) => ({ default: m.PlannedView })),
);
const SettingsView = lazy(() =>
  import("@/views/settings").then((m) => ({ default: m.SettingsView })),
);

type Gate = "checking" | "sign-in" | "error" | "ready";

export default function App() {
  const queryClient = useQueryClient();
  const [view, setView] = useState<View>(() => parseView(location.hash));
  const [gate, setGate] = useState<Gate>("checking");
  const [gateError, setGateError] = useState<string | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);

  const go = useCallback((next: View) => {
    setView(next);
    if (parseView(location.hash) !== next) location.hash = next;
  }, []);

  const checkSession = useCallback(async () => {
    setGate("checking");
    setGateError(null);
    try {
      const current = await session();
      setGate(current.password && !current.authenticated ? "sign-in" : "ready");
    } catch (e) {
      setGateError(errorMessage(e));
      setGate("error");
    }
  }, []);

  useEffect(() => {
    if (parseView(location.hash) !== view) {
      history.replaceState(null, "", `#${view}`);
    }
    const sync = () => setView(parseView(location.hash));
    window.addEventListener("hashchange", sync);
    window.addEventListener("popstate", sync);
    onSignedOut(() => setGate("sign-in"));
    void checkSession();
    return () => {
      window.removeEventListener("hashchange", sync);
      window.removeEventListener("popstate", sync);
    };
  }, [checkSession]); // eslint-disable-line react-hooks/exhaustive-deps

  const machineQuery = useQuery({
    queryKey: ["machine"],
    queryFn: () => api.machine(),
    enabled: gate === "ready",
  });

  const machineInfo = machineQuery.data;
  const configured = Boolean(machineInfo?.repo && machineInfo?.host);

  const planQuery = useQuery({
    queryKey: ["repoData", machineInfo?.repo, machineInfo?.host],
    queryFn: async () => {
      const [overview, plan] = await Promise.all([api.overview(), api.plan()]);
      return { overview, plan };
    },
    enabled: gate === "ready" && configured,
  });

  const gitQuery = useQuery({
    queryKey: ["repoStatus", machineInfo?.repo],
    queryFn: () => api.repoStatus(),
    enabled: gate === "ready" && configured,
  });

  const refreshAll = useCallback(() => {
    if (gate !== "ready" || !configured) return;
    void planQuery.refetch();
    void gitQuery.refetch();
  }, [gate, configured, planQuery, gitQuery]);

  // Re-read repo & plan when the window regains focus (e.g. after terminal commits).
  useEffect(() => {
    window.addEventListener("focus", refreshAll);
    return () => window.removeEventListener("focus", refreshAll);
  }, [refreshAll]);

  // Resume active backend job on startup.
  useEffect(() => {
    if (gate === "ready") void jobs.resume();
  }, [gate]);

  // Refresh plan & git status when a job finishes.
  const { current: currentJob } = useJobs();
  const lastFinishedId = useRef<string | null>(null);
  useEffect(() => {
    if (!currentJob || currentJob.status === "running" || !configured) return;
    const key = `${currentJob.id}:${currentJob.status}`;
    if (lastFinishedId.current === key) return;
    lastFinishedId.current = key;
    void queryClient.invalidateQueries({ queryKey: ["repoData"] });
    void queryClient.invalidateQueries({ queryKey: ["repoStatus"] });
    if (currentJob.kind === "nix" || currentJob.kind === "nixSwitch") {
      void queryClient.invalidateQueries({ queryKey: ["nixStatus"] });
    }
  }, [currentJob, configured, queryClient]);

  const { pending, conflicts } = useMemo(() => {
    const plan = planQuery.data?.plan;
    if (!plan) return { pending: 0, conflicts: 0 };
    const actions = [...plan.items, ...plan.packages, ...plan.macos].map((i) => i.action);
    return {
      pending: actions.filter((a) => a !== "ok").length,
      conflicts: actions.filter((a) => a === "conflict").length,
    };
  }, [planQuery.data]);

  const handleMachineSaved = async () => {
    await machineQuery.refetch();
    void queryClient.invalidateQueries({ queryKey: ["repoData"] });
    void queryClient.invalidateQueries({ queryKey: ["repoStatus"] });
    go("changes");
  };

  if (gate === "sign-in") {
    return <LoginView onSignedIn={() => setGate("ready")} />;
  }
  if (gate === "error") {
    return (
      <ErrorState
        title="Could not reach kitout"
        message={gateError ?? undefined}
        action={
          <Button variant="outline" onClick={() => void checkSession()}>
            Try again
          </Button>
        }
      />
    );
  }
  if (gate === "checking") {
    return <LoadingState label="Starting kitout…" />;
  }

  const activeView: View = configured ? view : "settings";

  const renderBody = () => {
    if (machineQuery.isLoading) {
      return <LoadingState label="Reading this machine…" />;
    }
    if (machineQuery.isError || !machineInfo) {
      return (
        <ErrorState
          title="Could not read this machine"
          message={machineQuery.error ? errorMessage(machineQuery.error) : undefined}
          action={
            <Button variant="outline" onClick={() => void machineQuery.refetch()}>
              Try again
            </Button>
          }
        />
      );
    }

    if (activeView === "settings") {
      return (
        <Suspense fallback={<LoadingState />}>
          <SettingsView
            machine={machineInfo}
            firstRun={!configured}
            onSaved={handleMachineSaved}
          />
        </Suspense>
      );
    }

    if (planQuery.isError) {
      return (
        <ErrorState
          title="Could not read the repo"
          message={errorMessage(planQuery.error)}
          action={
            <Button variant="outline" onClick={() => go("settings")}>
              Open settings
            </Button>
          }
        />
      );
    }

    if (planQuery.isLoading && !planQuery.data) {
      return <LoadingState label="Reading the repo…" />;
    }

    return (
      <Suspense fallback={<LoadingState />}>
        {activeView === "overview" && (
          <OverviewView
            overview={planQuery.data?.overview}
            plan={planQuery.data?.plan}
            repo={gitQuery.data ?? null}
            go={go}
          />
        )}
        {activeView === "changes" && (
          <ChangesView
            plan={planQuery.data?.plan}
            loading={planQuery.isFetching}
            onRefresh={() => void planQuery.refetch()}
          />
        )}
        {activeView === "repo" && (
          <RepoView
            status={gitQuery.data ?? null}
            loading={gitQuery.isFetching}
            error={gitQuery.error ? errorMessage(gitQuery.error) : null}
            onRefresh={() => void gitQuery.refetch()}
          />
        )}
        {activeView === "files" && <FilesView plan={planQuery.data?.plan} />}
        {activeView === "packages" && (
          <PackagesView
            plan={planQuery.data?.plan}
            loading={planQuery.isFetching}
            onRefresh={() => void planQuery.refetch()}
          />
        )}
        {activeView === "nix" && <NixView />}
        {activeView === "agents" && (
          <AgentsView
            onSaved={async () => {
              await planQuery.refetch();
              void gitQuery.refetch();
            }}
          />
        )}
        {activeView === "secrets" && <SecretsView />}
        {activeView === "backups" && <BackupsView />}
        {activeView === "doctor" && <DoctorView />}
        {activeView === "machines" && <PlannedView id="machines" />}
      </Suspense>
    );
  };

  return (
    <SidebarProvider className="h-full min-h-0 overflow-hidden">
      <AppSidebar
        view={activeView}
        onSelect={go}
        onOpenPalette={() => setPaletteOpen(true)}
        host={machineInfo?.host ?? null}
        pending={pending}
        conflicts={conflicts}
        repo={gitQuery.data ?? null}
      />
      <SidebarInset className="flex h-full min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        <JobStatus />
        <div className="min-h-0 flex-1 overflow-hidden">{renderBody()}</div>
        {configured && (
          <MobileNav
            view={activeView}
            onSelect={go}
            pending={pending}
            conflicts={conflicts}
          />
        )}
      </SidebarInset>
      <CommandPalette
        open={paletteOpen}
        onOpenChange={setPaletteOpen}
        onSelectView={go}
        onRefresh={refreshAll}
        plan={planQuery.data?.plan}
        repo={gitQuery.data ?? null}
      />
    </SidebarProvider>
  );
}
