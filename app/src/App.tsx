import { AlertTriangle } from "lucide-solid";
import { createResource, createSignal, Match, Show, Switch } from "solid-js";
import { EmptyState } from "./components/page";
import { Sidebar, type View } from "./components/sidebar";
import { Button } from "./components/ui/button";
import { api, errorMessage, type ApplyEvent, type PackageBackend, type Resolution } from "./lib/api";
import { ChangesView } from "./views/changes";
import { FilesView } from "./views/files";
import { NixView } from "./views/nix";
import { OverviewView } from "./views/overview";
import { PackagesView } from "./views/packages";
import { PlannedView } from "./views/planned";
import { SettingsView } from "./views/settings";

export default function App() {
  const [view, setView] = createSignal<View>((location.hash.slice(1) as View) || "overview");
  const [machine, { refetch: refetchMachine }] = createResource(api.machine);
  const configured = () => !!machine()?.repo && !!machine()?.host;

  const [data, { refetch }] = createResource(
    () => (configured() ? machine() : undefined),
    async () => {
      const [overview, plan] = await Promise.all([api.overview(), api.plan()]);
      return { overview, plan };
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
    <div class="flex h-full">
      <Sidebar
        view={view()}
        onSelect={setView}
        host={machine()?.host ?? null}
        pending={pending()}
        conflicts={conflicts()}
      />
      <main class="min-w-0 flex-1">
        <Show when={machine()}>
          <Show
            when={configured() && view() !== "settings"}
            fallback={<SettingsView machine={machine()} firstRun={!configured()} onSaved={saved} />}
          >
            <Show
              when={!data.error}
              fallback={
                <EmptyState icon={<AlertTriangle />} title="Could not read the repo">
                  <div class="selectable space-y-3">
                    <p class="font-mono">{errorMessage(data.error)}</p>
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
                  <ChangesView plan={data()?.plan} loading={data.loading} onRefresh={refetch} onApply={apply} />
                </Match>
                <Match when={view() === "files"}>
                  <FilesView plan={data()?.plan} />
                </Match>
                <Match when={view() === "packages"}>
                  <PackagesView plan={data()?.plan} onReconcile={reconcile} />
                </Match>
                <Match when={view() === "nix"}>
                  <NixView />
                </Match>
                <Match when={["agents", "secrets", "updates", "machines"].includes(view())}>
                  <PlannedView id={view() as "agents" | "secrets" | "updates" | "machines"} />
                </Match>
              </Switch>
            </Show>
          </Show>
        </Show>
      </main>
    </div>
  );
}
