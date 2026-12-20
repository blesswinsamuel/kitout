import { AlertTriangle } from "lucide-solid";
import { createResource, createSignal, Match, onMount, Show, Switch } from "solid-js";
import { EmptyState } from "./components/page";
import { Sidebar, type View } from "./components/sidebar";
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
import { AgentsView } from "./views/agents";
import { ChangesView } from "./views/changes";
import { FilesView } from "./views/files";
import { LoginView } from "./views/login";
import { NixView } from "./views/nix";
import { OverviewView } from "./views/overview";
import { PackagesView } from "./views/packages";
import { PlannedView } from "./views/planned";
import { SettingsView } from "./views/settings";

/**
 * A browser may need the web UI's password before anything is read; the
 * desktop app goes straight through.
 */
type Gate = "checking" | "sign-in" | "error" | "ready";

export default function App() {
  const [view, setView] = createSignal<View>((location.hash.slice(1) as View) || "overview");
  const [gate, setGate] = createSignal<Gate>("checking");
  const [gateError, setGateError] = createSignal<string | null>(null);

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
    onSignedOut(() => setGate("sign-in"));
    void check();
  });

  const [machine, { refetch: refetchMachine }] = createResource(
    () => (gate() === "ready" ? true : undefined),
    api.machine,
  );
  const configured = () => !!machine()?.repo && !!machine()?.host;

  type RepoState =
    | { overview: Overview; plan: Plan; error: null }
    | { overview: undefined; plan: undefined; error: string };
  const [data, { refetch }] = createResource<
    RepoState,
    true | MachineInfo
  >(
    () => (configured() ? machine() : undefined),
    async () => {
      try {
        const [overview, plan] = await Promise.all([api.overview(), api.plan()]);
        return { overview, plan, error: null };
      } catch (e) {
        return { overview: undefined, plan: undefined, error: errorMessage(e) };
      }
    },
  );

  const actions = () => {
    const plan = data()?.plan;
    if (!plan) return [];
    return [...plan.items, ...plan.packages, ...plan.macos].map((i) => i.action);
  };
  const pending = () => actions().filter((a) => a !== "ok").length;
  const conflicts = () => actions().filter((a) => a === "conflict").length;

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
    setView("changes");
  };

  /** Applies one backend's package changes; the view reports the failures. */
  const reconcile = async (backend: PackageBackend, onEvent: (event: ApplyEvent) => void) => {
    const report = await api.applyPackages(backend, onEvent);
    await refetch();
    return report;
  };

  return (
    <Switch>
      <Match when={gate() === "sign-in"}>
        <LoginView onSignedIn={() => setGate("ready")} />
      </Match>
      <Match when={gate() === "error"}>
        <EmptyState icon={<AlertTriangle />} title="Could not reach loadout">
          <div class="selectable space-y-3">
            <p class="font-mono">{gateError()}</p>
            <Button variant="outline" onClick={() => void check()}>
              Try again
            </Button>
          </div>
        </EmptyState>
      </Match>
      <Match when={gate() === "checking"}>{null}</Match>
      <Match when={gate() === "ready"}>
        <div class="flex h-full">
          <Sidebar
            view={view()}
            onSelect={setView}
            host={machine()?.host ?? null}
            pending={pending()}
            conflicts={conflicts()}
          />
          <main class="min-w-0 flex-1">
            <Show
              when={machine()}
              fallback={
                <Show when={machine.error}>
                  <EmptyState icon={<AlertTriangle />} title="Could not read this machine">
                    <div class="selectable space-y-3">
                      <p class="font-mono">{errorMessage(machine.error)}</p>
                      <Button variant="outline" onClick={() => void refetchMachine()}>
                        Try again
                      </Button>
                    </div>
                  </EmptyState>
                </Show>
              }
            >
              <Show
                when={configured() && view() !== "settings"}
                fallback={<SettingsView machine={machine()} firstRun={!configured()} onSaved={saved} />}
              >
                <Show
                  when={!data()?.error}
                  fallback={
                    <EmptyState icon={<AlertTriangle />} title="Could not read the repo">
                      <div class="selectable space-y-3">
                        <p class="font-mono">{data()?.error}</p>
                        <Button variant="outline" onClick={() => setView("settings")}>
                          Open settings
                        </Button>
                      </div>
                    </EmptyState>
                  }
                >
                  <Switch>
                    <Match when={view() === "overview"}>
                      <OverviewView overview={data()?.overview} plan={data()?.plan} go={setView} />
                    </Match>
                    <Match when={view() === "changes"}>
                      <ChangesView
                        plan={data()?.plan}
                        loading={data.loading}
                        onRefresh={refetch}
                        onApply={apply}
                      />
                    </Match>
                    <Match when={view() === "files"}>
                      <FilesView plan={data()?.plan} />
                    </Match>
                    <Match when={view() === "packages"}>
                      <PackagesView
                        plan={data()?.plan}
                        onReconcile={reconcile}
                        onRefresh={refetch}
                      />
                    </Match>
                    <Match when={view() === "nix"}>
                      <NixView />
                    </Match>
                    <Match when={view() === "agents"}>
                      <AgentsView
                        onSaved={async () => {
                          await refetch();
                        }}
                      />
                    </Match>
                    <Match when={["secrets", "machines"].includes(view())}>
                      <PlannedView id={view() as "secrets" | "machines"} />
                    </Match>
                  </Switch>
                </Show>
              </Show>
            </Show>
          </main>
        </div>
      </Match>
    </Switch>
  );
}
