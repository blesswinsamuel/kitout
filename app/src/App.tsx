import { Loader2 } from "lucide-solid";
import {
  createEffect,
  createMemo,
  createResource,
  createSignal,
  lazy,
  Match,
  onCleanup,
  onMount,
  Show,
  Suspense,
  Switch,
  type JSX,
} from "solid-js";
import { ErrorState, LoadingState } from "./components/page";
import { Sidebar } from "./components/sidebar";
import { Button } from "./components/ui/button";
import {
  api,
  errorMessage,
  onSignedOut,
  session,
  type ApplyEvent,
  type MachineInfo,
  type Overview,
  type PackageBackend,
  type Plan,
  type Resolution,
} from "./lib/api";
import { parseView, type View } from "./lib/routes";
import { LoginView } from "./views/login";
import { OverviewView } from "./views/overview";

const ChangesView = lazy(() =>
  import("./views/changes").then((m) => ({ default: m.ChangesView })),
);
const FilesView = lazy(() => import("./views/files").then((m) => ({ default: m.FilesView })));
const PackagesView = lazy(() =>
  import("./views/packages").then((m) => ({ default: m.PackagesView })),
);
const NixView = lazy(() => import("./views/nix").then((m) => ({ default: m.NixView })));
const AgentsView = lazy(() => import("./views/agents").then((m) => ({ default: m.AgentsView })));
const PlannedView = lazy(() =>
  import("./views/planned").then((m) => ({ default: m.PlannedView })),
);
const SettingsView = lazy(() =>
  import("./views/settings").then((m) => ({ default: m.SettingsView })),
);

/**
 * A browser may need the web UI's password before anything is read; the
 * desktop app goes straight through.
 */
type Gate = "checking" | "sign-in" | "error" | "ready";

interface MachineState {
  info: MachineInfo | null;
  error: string | null;
}

type RepoState =
  | { overview: Overview; plan: Plan; error: null }
  | { overview: undefined; plan: undefined; error: string };

function ViewSlot(props: {
  id: View;
  mounted: ReadonlySet<View>;
  visible: boolean;
  children: JSX.Element;
}) {
  return (
    <Show when={props.mounted.has(props.id)}>
      <div class="h-full min-h-0" classList={{ hidden: !props.visible }}>
        <Suspense fallback={<LoadingState />}>{props.children}</Suspense>
      </div>
    </Show>
  );
}

export default function App() {
  const [view, setView] = createSignal<View>(parseView(location.hash));
  const [gate, setGate] = createSignal<Gate>("checking");
  const [gateError, setGateError] = createSignal<string | null>(null);
  const [mounted, setMounted] = createSignal<Set<View>>(new Set());

  const go = (next: View) => {
    setView(next);
    if (parseView(location.hash) !== next) location.hash = next;
  };

  const check = async () => {
    setGate("checking");
    setGateError(null);
    try {
      const current = await session();
      setGate(current.password && !current.authenticated ? "sign-in" : "ready");
    } catch (e) {
      setGateError(errorMessage(e));
      setGate("error");
    }
  };

  onMount(() => {
    if (parseView(location.hash) !== view()) {
      history.replaceState(null, "", `#${view()}`);
    }
    const sync = () => setView(parseView(location.hash));
    window.addEventListener("hashchange", sync);
    window.addEventListener("popstate", sync);
    onSignedOut(() => setGate("sign-in"));
    void check();
    onCleanup(() => {
      window.removeEventListener("hashchange", sync);
      window.removeEventListener("popstate", sync);
    });
  });

  const [machine, { refetch: refetchMachine }] = createResource(
    () => (gate() === "ready" ? true : undefined),
    async (): Promise<MachineState> => {
      try {
        return { info: await api.machine(), error: null };
      } catch (e) {
        return { info: null, error: errorMessage(e) };
      }
    },
  );
  const machineInfo = () => machine()?.info ?? undefined;
  const configured = () => !!machineInfo()?.repo && !!machineInfo()?.host;

  const [data, { refetch }] = createResource<RepoState, MachineInfo>(
    () => (configured() ? machineInfo() : undefined),
    async () => {
      try {
        const [overview, plan] = await Promise.all([api.overview(), api.plan()]);
        return { overview, plan, error: null };
      } catch (e) {
        return { overview: undefined, plan: undefined, error: errorMessage(e) };
      }
    },
  );

  // Mount a view the first time it is opened, then keep it alive so switching
  // back is instant and keeps its scroll position, resource data and drafts.
  createEffect(() => {
    if (gate() !== "ready" || !machine()) return;
    const target: View = configured() ? view() : "settings";
    setMounted((previous) =>
      previous.has(target) ? previous : new Set(previous).add(target),
    );
  });

  const actions = createMemo(() => {
    const plan = data()?.plan;
    if (!plan) return [];
    return [...plan.items, ...plan.packages, ...plan.macos].map((i) => i.action);
  });
  const pending = createMemo(() => actions().filter((a) => a !== "ok").length);
  const conflicts = createMemo(() => actions().filter((a) => a === "conflict").length);

  /** Applies the plan; the view streams the progress and reports the failures. */
  const apply = async (
    resolutions: Record<string, Resolution>,
    onEvent: (event: ApplyEvent) => void,
  ) => {
    const report = await api.apply(resolutions, onEvent);
    await refetch();
    return report;
  };

  const saved = async () => {
    await refetchMachine();
    go("changes");
  };

  /** Applies one backend's package changes; the view reports the failures. */
  const reconcile = async (backend: PackageBackend, onEvent: (event: ApplyEvent) => void) => {
    const report = await api.applyPackages(backend, onEvent);
    await refetch();
    return report;
  };

  const repoError = () => data()?.error;
  const showSettings = () => !configured() || view() === "settings";
  const showRepoViews = () => configured() && view() !== "settings";

  return (
    <Switch>
      <Match when={gate() === "sign-in"}>
        <LoginView onSignedIn={() => setGate("ready")} />
      </Match>
      <Match when={gate() === "error"}>
        <ErrorState
          title="Could not reach loadout"
          message={gateError() ?? undefined}
          action={
            <Button variant="outline" onClick={() => void check()}>
              Try again
            </Button>
          }
        />
      </Match>
      <Match when={gate() === "checking"}>
        <div class="flex h-full flex-col items-center justify-center gap-3 text-muted-foreground">
          <Loader2 class="size-5 animate-spin" />
          <span class="text-xs">Starting loadout…</span>
        </div>
      </Match>
      <Match when={gate() === "ready"}>
        <div class="flex h-full">
          <Sidebar
            view={configured() ? view() : "settings"}
            onSelect={go}
            host={machineInfo()?.host ?? null}
            pending={pending()}
            conflicts={conflicts()}
          />
          <main class="min-w-0 flex-1">
            <Show
              when={machine()}
              fallback={<LoadingState label="Reading this machine…" />}
            >
              <Show
                when={machineInfo()}
                fallback={
                  <ErrorState
                    title="Could not read this machine"
                    message={machine()?.error ?? undefined}
                    action={
                      <Button variant="outline" onClick={() => void refetchMachine()}>
                        Try again
                      </Button>
                    }
                  />
                }
              >
                <ViewSlot id="settings" mounted={mounted()} visible={showSettings()}>
                  <SettingsView
                    machine={machineInfo()}
                    firstRun={!configured()}
                    onSaved={saved}
                  />
                </ViewSlot>

                <Show when={showRepoViews()}>
                  <Show
                    when={repoError()}
                    fallback={
                      <Show when={data()} fallback={<LoadingState label="Reading the repo…" />}>
                        <ViewSlot id="overview" mounted={mounted()} visible={view() === "overview"}>
                          <OverviewView
                            overview={data()?.overview}
                            plan={data()?.plan}
                            go={go}
                          />
                        </ViewSlot>
                        <ViewSlot id="changes" mounted={mounted()} visible={view() === "changes"}>
                          <ChangesView
                            plan={data()?.plan}
                            loading={data.loading}
                            onRefresh={() => void refetch()}
                            onApply={apply}
                          />
                        </ViewSlot>
                        <ViewSlot id="files" mounted={mounted()} visible={view() === "files"}>
                          <FilesView plan={data()?.plan} />
                        </ViewSlot>
                        <ViewSlot id="packages" mounted={mounted()} visible={view() === "packages"}>
                          <PackagesView
                            plan={data()?.plan}
                            loading={data.loading}
                            onReconcile={reconcile}
                            onRefresh={() => void refetch()}
                          />
                        </ViewSlot>
                        <ViewSlot id="nix" mounted={mounted()} visible={view() === "nix"}>
                          <NixView />
                        </ViewSlot>
                        <ViewSlot id="agents" mounted={mounted()} visible={view() === "agents"}>
                          <AgentsView
                            onSaved={async () => {
                              await refetch();
                            }}
                          />
                        </ViewSlot>
                        <ViewSlot
                          id="secrets"
                          mounted={mounted()}
                          visible={view() === "secrets"}
                        >
                          <PlannedView id="secrets" />
                        </ViewSlot>
                        <ViewSlot
                          id="machines"
                          mounted={mounted()}
                          visible={view() === "machines"}
                        >
                          <PlannedView id="machines" />
                        </ViewSlot>
                      </Show>
                    }
                  >
                    {(error) => (
                      <ErrorState
                        title="Could not read the repo"
                        message={error()}
                        action={
                          <Button variant="outline" onClick={() => go("settings")}>
                            Open settings
                          </Button>
                        }
                      />
                    )}
                  </Show>
                </Show>
              </Show>
            </Show>
          </main>
        </div>
      </Match>
    </Switch>
  );
}
