import { open } from "@tauri-apps/plugin-dialog";
import { Check, ExternalLink, FolderOpen, GitBranch, Loader2, TriangleAlert } from "lucide-solid";
import { createEffect, createResource, createSignal, For, onMount, Show } from "solid-js";
import { PageHeader } from "../components/page";
import { Alert, AlertDescription } from "../components/ui/alert";
import { Button } from "../components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../components/ui/card";
import { Input } from "../components/ui/input";
import { Label } from "../components/ui/label";
import { Switch } from "../components/ui/switch";
import {
  api,
  errorMessage,
  inTauri,
  signOut,
  web,
  type HostSummary,
  type MachineInfo,
} from "../lib/api";
import { cn } from "../lib/utils";

/** Offered on a machine that has not been pointed at a repo yet. */
const DEFAULT_REPO = "~/dotfiles";

/**
 * Serving the UI to a browser: the app hosts the server while it runs, and the
 * Vite dev server proxies `/api` to this port, which is how devyard reaches it.
 */
function WebCard() {
  const [enabled, setEnabled] = createSignal(false);
  const [port, setPort] = createSignal("1421");
  const [password, setPassword] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [status, { mutate }] = createResource(async () => {
    try {
      return await web.status();
    } catch (e) {
      setError(errorMessage(e));
      return null;
    }
  });

  // The saved settings arrive after the first render.
  createEffect(() => {
    const current = status();
    if (!current) return;
    setEnabled(current.enabled);
    setPort(String(current.port));
  });

  const apply = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const save = () => {
    const number = Number(port());
    if (!Number.isInteger(number) || number < 1 || number > 65535) {
      setError("The port must be between 1 and 65535.");
      return;
    }
    void apply(async () => {
      mutate(await web.save(enabled(), number, password().trim() || null));
      setPassword("");
    });
  };

  const removePassword = () => void apply(async () => mutate(await web.clearPassword()));

  const openInBrowser = () =>
    void apply(async () => {
      await web.open();
    });

  return (
    <Card class="gap-0">
      <CardHeader class="border-b">
        <CardTitle>Web UI</CardTitle>
        <CardDescription>Serve this UI to a browser on this machine, and through devyard.</CardDescription>
      </CardHeader>
      <CardContent class="space-y-3 pt-4">
        <div class="flex items-center justify-between gap-4">
          <Label for="web-enabled">Serve in a browser</Label>
          <Switch id="web-enabled" size="sm" checked={enabled()} onChange={setEnabled} />
        </div>
        <div class="flex items-center justify-between gap-4">
          <Label for="web-port">Port</Label>
          <Input
            id="web-port"
            value={port()}
            onInput={(e) => setPort(e.currentTarget.value)}
            class="w-20 text-right font-mono max-sm:w-24"
          />
        </div>
        <div class="flex gap-2">
          <Input
            type="password"
            value={password()}
            onInput={(e) => setPassword(e.currentTarget.value)}
            placeholder={status()?.hasPassword ? "A password is set" : "No password"}
            autocomplete="new-password"
            aria-label="Password"
            class="min-w-0 flex-1"
          />
          <Show when={status()?.hasPassword}>
            <Button variant="outline" onClick={removePassword} disabled={busy()}>
              Remove
            </Button>
          </Show>
        </div>
        <div class="text-[11px] text-muted-foreground">
          Without a password, anything that can reach the port sees the UI. The server listens on this
          machine only; devyard proxies it. Changing the password signs browsers out.
        </div>
        <Show when={error()}>
          <Alert variant="destructive" class="selectable">
            <TriangleAlert />
            <AlertDescription>{error()}</AlertDescription>
          </Alert>
        </Show>
        <div class="flex flex-wrap items-center justify-between gap-2">
          <span class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
            {status()?.running ? status()?.url : "not running"}
          </span>
          <div class="flex gap-2">
            <Button variant="outline" onClick={openInBrowser} disabled={!status()?.running || busy()}>
              <ExternalLink /> Open
            </Button>
            <Button onClick={save} disabled={busy()}>
              {busy() ? "Saving…" : "Save"}
            </Button>
          </div>
        </div>
      </CardContent>
    </Card>
  );
}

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
  const [loadingHosts, setLoadingHosts] = createSignal(false);
  let loadToken = 0;

  const loadHosts = async (path: string) => {
    const token = ++loadToken;
    setError(null);
    setHosts([]);
    setMissing(false);
    if (!path) {
      setLoadingHosts(false);
      return;
    }
    setLoadingHosts(true);
    try {
      const state = await api.repoState(path);
      if (token !== loadToken) return;
      if (!state.exists) {
        setMissing(true);
        return;
      }
      if (!state.hasConfig) {
        setError(`${path} has no loadout.yaml.`);
        return;
      }
      const hs = await api.listHosts(path);
      if (token !== loadToken) return;
      setHosts(hs);
      if (hs.some((h) => h.name === host())) return;
      const byHostname = hs.find((h) => h.name === props.machine?.hostname);
      setHost(byHostname?.name ?? hs[0]?.name ?? "");
    } catch (e) {
      if (token === loadToken) setError(errorMessage(e));
    } finally {
      if (token === loadToken) setLoadingHosts(false);
    }
  };
  onMount(() => {
    if (repo()) void loadHosts(repo());
  });

  const pick = async () => {
    // The dialog is the desktop app's; a browser types the path instead.
    if (!inTauri) return;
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
      <div class="flex-1 overflow-y-auto p-4 sm:p-5">
        <div class="mx-auto max-w-xl space-y-4">
          <Show when={props.firstRun}>
            <div class="space-y-1 pb-2">
              <div class="text-lg font-semibold">Welcome to loadout</div>
              <div class="text-xs text-muted-foreground">
                Point loadout at the repo that holds your <span class="font-mono">loadout.yaml</span>, then pick which
                host this machine is. Nothing is changed until you review and apply.
              </div>
            </div>
          </Show>

          <Card class="gap-0">
            <CardHeader class="border-b">
              <CardTitle>Repo</CardTitle>
              <CardDescription>Your dotfiles repo, cloned on this machine.</CardDescription>
            </CardHeader>
            <CardContent class="space-y-3 pt-4">
              <div class="flex gap-2">
                <Input
                  value={repo()}
                  onChange={(e) => {
                    setRepo(e.currentTarget.value);
                    void loadHosts(e.currentTarget.value);
                  }}
                  placeholder="~/dotfiles"
                  aria-label="Repo path"
                  class="min-w-0 flex-1 font-mono"
                />
                <Button variant="outline" onClick={pick}>
                  <FolderOpen /> Choose…
                </Button>
              </div>
              <Show when={missing()}>
                <div class="space-y-2 border-t pt-3">
                  <div class="text-xs text-muted-foreground">
                    <span class="font-mono">{repo()}</span> does not exist yet. Clone your repo into it.
                  </div>
                  <div class="flex gap-2">
                    <Input
                      value={gitUrl()}
                      onInput={(e) => setGitUrl(e.currentTarget.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") void clone();
                      }}
                      placeholder="git@github.com:you/dotfiles.git"
                      aria-label="Git URL"
                      class="min-w-0 flex-1 font-mono"
                    />
                    <Button onClick={() => void clone()} disabled={!gitUrl().trim() || cloning()}>
                      <GitBranch /> {cloning() ? "Cloning…" : "Clone"}
                    </Button>
                  </div>
                </div>
              </Show>
            </CardContent>
          </Card>

          <Card class="gap-0">
            <CardHeader class="border-b">
              <CardTitle>Host</CardTitle>
              <CardDescription>Which machine in the repo this is.</CardDescription>
            </CardHeader>
            <div class="space-y-1 p-2">
              <Show
                when={hosts().length > 0}
                fallback={
                  <div class="flex items-center gap-2 p-2 text-xs text-muted-foreground">
                    <Show when={loadingHosts()}>
                      <Loader2 class="size-3.5 animate-spin" />
                    </Show>
                    <span>
                      {loadingHosts()
                        ? "Looking for hosts…"
                        : missing()
                          ? "Clone the repo to list its hosts."
                          : "Choose a repo first."}
                    </span>
                  </div>
                }
              >
                <For each={hosts()}>
                  {(h) => (
                    <button
                      type="button"
                      onClick={() => setHost(h.name)}
                      class={cn(
                        "flex w-full flex-wrap items-center justify-between gap-x-2 gap-y-1 rounded-md border px-3 py-2 text-left outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
                        host() === h.name
                          ? "border-primary bg-primary/5"
                          : "border-transparent hover:bg-accent/60",
                      )}
                    >
                      <span class="flex items-center gap-1.5 font-medium">
                        <Check
                          class={cn(
                            "size-3.5 text-primary",
                            host() === h.name ? "opacity-100" : "opacity-0",
                          )}
                        />
                        {h.name}
                      </span>
                      <span class="truncate text-xs text-muted-foreground">
                        {h.profiles.join(" → ")}
                      </span>
                    </button>
                  )}
                </For>
              </Show>
            </div>
          </Card>

          <Show when={inTauri && !props.firstRun}>
            <WebCard />
          </Show>

          <Show when={error()}>
            <Alert variant="destructive" class="selectable">
              <TriangleAlert />
              <AlertDescription>{error()}</AlertDescription>
            </Alert>
          </Show>

          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="min-w-0 truncate text-[11px] text-muted-foreground">
              Saved to {props.machine?.configPath}
            </span>
            <Button onClick={save} disabled={!repo() || !host() || saving()}>
              {saving() ? "Saving…" : props.firstRun ? "Continue" : "Save"}
            </Button>
          </div>

          <div class="flex items-center justify-center gap-3 pt-4 text-[11px] text-muted-foreground">
            <span>loadout {props.machine?.version}</span>
            <Show when={!inTauri}>
              <button
                type="button"
                class="underline-offset-2 hover:text-foreground hover:underline"
                onClick={() => {
                  signOut();
                  location.reload();
                }}
              >
                Sign out
              </button>
            </Show>
          </div>
        </div>
      </div>
    </div>
  );
}
