import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, GitBranch } from "lucide-solid";
import { createSignal, For, Show } from "solid-js";
import { PageHeader } from "../components/page";
import { Button } from "../components/ui/button";
import { Card, CardHeader } from "../components/ui/card";
import { api, errorMessage, type HostSummary, type MachineInfo } from "../lib/api";
import { cn } from "../lib/cn";

/** Offered on a machine that has not been pointed at a repo yet. */
const DEFAULT_REPO = "~/dotfiles";

/** Machine setup: which repo and which host. Also the first-run screen. */
export function SettingsView(props: { machine: MachineInfo | undefined; firstRun: boolean; onSaved: () => void }) {
  const [repo, setRepo] = createSignal(props.machine?.repo ?? DEFAULT_REPO);
  const [host, setHost] = createSignal(props.machine?.host ?? "");
  const [hosts, setHosts] = createSignal<HostSummary[]>([]);
  const [missing, setMissing] = createSignal(false);
  const [gitUrl, setGitUrl] = createSignal("");
  const [cloning, setCloning] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [saving, setSaving] = createSignal(false);

  const loadHosts = async (path: string) => {
    setError(null);
    setHosts([]);
    setMissing(false);
    if (!path) return;
    try {
      const state = await api.repoState(path);
      if (!state.exists) {
        setMissing(true);
        return;
      }
      if (!state.hasConfig) {
        setError(`${path} has no loadout.yaml.`);
        return;
      }
      const hs = await api.listHosts(path);
      setHosts(hs);
      if (hs.some((h) => h.name === host())) return;
      const byHostname = hs.find((h) => h.name === props.machine?.hostname);
      setHost(byHostname?.name ?? hs[0]?.name ?? "");
    } catch (e) {
      setError(errorMessage(e));
    }
  };
  if (repo()) void loadHosts(repo());

  const pick = async () => {
    const dir = await open({ directory: true, title: "Choose the repo that contains loadout.yaml" });
    if (typeof dir === "string") {
      setRepo(dir);
      await loadHosts(dir);
    }
  };

  const clone = async () => {
    if (!gitUrl().trim() || !repo()) return;
    setCloning(true);
    setError(null);
    try {
      const path = await api.cloneRepo(gitUrl().trim(), repo());
      setRepo(path);
      setGitUrl("");
      await loadHosts(path);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setCloning(false);
    }
  };

  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      await api.setMachine(repo(), host());
      props.onSaved();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div class="flex h-full flex-col">
      <PageHeader title={props.firstRun ? "Set up this machine" : "Settings"} />
      <div class="flex-1 overflow-y-auto p-5">
        <div class="mx-auto max-w-xl space-y-4">
          <Show when={props.firstRun}>
            <div class="space-y-1 pb-2">
              <div class="text-lg font-semibold">Welcome to loadout</div>
              <div class="text-muted-foreground">
                Point loadout at the repo that holds your <span class="font-mono">loadout.yaml</span>, then pick which
                host this machine is. Nothing is changed until you review and apply.
              </div>
            </div>
          </Show>

          <Card>
            <CardHeader title="Repo" description="Your dotfiles repo, cloned on this machine." />
            <div class="flex gap-2 p-4">
              <input
                value={repo()}
                onChange={(e) => {
                  setRepo(e.currentTarget.value);
                  void loadHosts(e.currentTarget.value);
                }}
                placeholder="~/dotfiles"
                class="h-7 min-w-0 flex-1 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40"
              />
              <Button variant="outline" onClick={pick}>
                <FolderOpen /> Choose…
              </Button>
            </div>
            <Show when={missing()}>
              <div class="space-y-2 border-t p-4">
                <div class="text-xs text-muted-foreground">
                  <span class="font-mono">{repo()}</span> does not exist yet. Clone your repo into it.
                </div>
                <div class="flex gap-2">
                  <input
                    value={gitUrl()}
                    onInput={(e) => setGitUrl(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") void clone();
                    }}
                    placeholder="git@github.com:you/dotfiles.git"
                    class="h-7 min-w-0 flex-1 rounded-md border bg-background px-2 font-mono text-[12px] outline-none focus:ring-2 focus:ring-primary/40"
                  />
                  <Button onClick={() => void clone()} disabled={!gitUrl().trim() || cloning()}>
                    <GitBranch /> {cloning() ? "Cloning…" : "Clone"}
                  </Button>
                </div>
              </div>
            </Show>
          </Card>

          <Card>
            <CardHeader title="Host" description="Which machine in the repo this is." />
            <div class="space-y-1 p-2">
              <Show when={hosts().length > 0} fallback={<div class="p-2 text-xs text-muted-foreground">Choose a repo first.</div>}>
                <For each={hosts()}>
                  {(h) => (
                    <button
                      type="button"
                      onClick={() => setHost(h.name)}
                      class={cn(
                        "flex w-full items-center justify-between rounded-md border px-3 py-2 text-left",
                        host() === h.name ? "border-primary bg-primary/5" : "border-transparent hover:bg-accent/60",
                      )}
                    >
                      <span class="font-medium">{h.name}</span>
                      <span class="text-xs text-muted-foreground">{h.profiles.join(" → ")}</span>
                    </button>
                  )}
                </For>
              </Show>
            </div>
          </Card>

          <Show when={error()}>
            <div class="selectable rounded-md border border-danger/40 bg-danger/10 px-3 py-2 text-xs text-danger">{error()}</div>
          </Show>

          <div class="flex items-center justify-between">
            <span class="text-[11px] text-muted-foreground">Saved to {props.machine?.configPath}</span>
            <Button onClick={save} disabled={!repo() || !host() || saving()}>
              {saving() ? "Saving…" : props.firstRun ? "Continue" : "Save"}
            </Button>
          </div>

          <Show when={!props.firstRun}>
            <div class="pt-4 text-center text-[11px] text-muted-foreground">loadout {props.machine?.version}</div>
          </Show>
        </div>
      </div>
    </div>
  );
}
