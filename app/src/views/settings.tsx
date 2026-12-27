import { useCallback, useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { useTheme } from "next-themes";
import {
  Check,
  ExternalLink,
  FolderOpen,
  GitBranch,
  Loader2,
  Monitor,
  Moon,
  Sun,
  TriangleAlert,
} from "lucide-react";
import { toast } from "sonner";
import { PageHeader } from "@/components/page";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  api,
  errorMessage,
  inTauri,
  signOut,
  web,
  type HostSummary,
  type MachineInfo,
} from "@/lib/api";
import { cn } from "@/lib/utils";

const DEFAULT_REPO = "~/dotfiles";

function WebCard() {
  const queryClient = useQueryClient();
  const statusQuery = useQuery({
    queryKey: ["webStatus"],
    queryFn: () => web.status(),
  });

  const [enabled, setEnabled] = useState(false);
  const [port, setPort] = useState("1421");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const current = statusQuery.data;
    if (!current) return;
    setEnabled(current.enabled);
    setPort(String(current.port));
  }, [statusQuery.data]);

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
    const number = Number(port);
    if (!Number.isInteger(number) || number < 1 || number > 65535) {
      setError("The port must be between 1 and 65535.");
      return;
    }
    void apply(async () => {
      const next = await web.save(enabled, number, password.trim() || null);
      queryClient.setQueryData(["webStatus"], next);
      setPassword("");
      toast.success("Web UI settings saved.");
    });
  };

  const removePassword = () =>
    void apply(async () => {
      const next = await web.clearPassword();
      queryClient.setQueryData(["webStatus"], next);
      toast.success("Web UI password removed.");
    });

  const openInBrowser = () =>
    void apply(async () => {
      await web.open();
    });

  const status = statusQuery.data;

  return (
    <Card className="gap-0 py-0">
      <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
        <CardTitle className="text-sm">Web UI</CardTitle>
        <CardDescription className="text-xs">
          Serve this UI to a browser on this machine, and through devyard.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-3 p-4 text-xs">
        <div className="flex items-center justify-between gap-4">
          <Label htmlFor="web-enabled" className="text-xs">
            Serve in a browser
          </Label>
          <Switch id="web-enabled" checked={enabled} onCheckedChange={setEnabled} />
        </div>
        <div className="flex items-center justify-between gap-4">
          <Label htmlFor="web-port" className="text-xs">
            Port
          </Label>
          <Input
            id="web-port"
            value={port}
            onChange={(e) => setPort(e.target.value)}
            className="h-8 w-24 text-right font-mono text-xs"
          />
        </div>
        <div className="flex gap-2">
          <Input
            type="password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            placeholder={status?.hasPassword ? "A password is set" : "No password"}
            autoComplete="new-password"
            aria-label="Password"
            className="h-8 min-w-0 flex-1 text-xs"
          />
          {status?.hasPassword && (
            <Button size="sm" variant="outline" onClick={removePassword} disabled={busy}>
              Remove
            </Button>
          )}
        </div>
        <div className="text-muted-foreground">
          Without a password, anything that can reach the port sees the UI. The server listens on
          this machine only; devyard proxies it. Changing the password signs browsers out.
        </div>
        {error && (
          <Alert variant="destructive">
            <TriangleAlert className="size-4" />
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}
        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <span className="min-w-0 truncate font-mono text-muted-foreground">
            {status?.running ? status.url : "not running"}
          </span>
          <div className="flex gap-2">
            <Button
              size="sm"
              variant="outline"
              onClick={openInBrowser}
              disabled={!status?.running || busy}
            >
              <ExternalLink className="size-3.5" /> Open
            </Button>
            <Button size="sm" onClick={save} disabled={busy}>
              {busy ? "Saving…" : "Save"}
            </Button>
          </div>
        </div>
      </CardContent>
    </Card>
  );
}

/** Machine setup: which repo and which host. Also the first-run screen. */
export function SettingsView({
  machine,
  firstRun,
  onSaved,
}: {
  machine: MachineInfo | undefined;
  firstRun: boolean;
  onSaved: () => void;
}) {
  const { theme = "system", setTheme } = useTheme();
  const [repo, setRepo] = useState(machine?.repo ?? DEFAULT_REPO);
  const [host, setHost] = useState(machine?.host ?? "");
  const [hosts, setHosts] = useState<HostSummary[]>([]);
  const [missing, setMissing] = useState(false);
  const [gitUrl, setGitUrl] = useState("");
  const [cloning, setCloning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [loadingHosts, setLoadingHosts] = useState(false);
  const loadTokenRef = useRef(0);

  const loadHosts = useCallback(
    async (path: string) => {
      const token = ++loadTokenRef.current;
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
        if (token !== loadTokenRef.current) return;
        if (!state.exists) {
          setMissing(true);
          return;
        }
        if (!state.hasConfig) {
          setError(`${path} has no kitout.yaml.`);
          return;
        }
        const hs = await api.listHosts(path);
        if (token !== loadTokenRef.current) return;
        setHosts(hs);
        setHost((current) => {
          if (hs.some((h) => h.name === current)) return current;
          const byHostname = hs.find((h) => h.name === machine?.hostname);
          return byHostname?.name ?? hs[0]?.name ?? "";
        });
      } catch (e) {
        if (token === loadTokenRef.current) setError(errorMessage(e));
      } finally {
        if (token === loadTokenRef.current) setLoadingHosts(false);
      }
    },
    [machine?.hostname],
  );

  useEffect(() => {
    if (repo) void loadHosts(repo);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const pick = async () => {
    if (!inTauri) return;
    const dir = await open({
      directory: true,
      title: "Choose the repo that contains kitout.yaml",
    });
    if (typeof dir === "string") {
      setRepo(dir);
      await loadHosts(dir);
    }
  };

  const clone = async () => {
    if (!gitUrl.trim() || !repo) return;
    setCloning(true);
    setError(null);
    try {
      const path = await api.cloneRepo(gitUrl.trim(), repo);
      setRepo(path);
      setGitUrl("");
      toast.success(`Cloned repository to ${path}.`);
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
      await api.setMachine(repo, host);
      toast.success("Machine configuration saved.");
      onSaved();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <PageHeader title={firstRun ? "Set up this machine" : "Settings"} />
      <div className="flex-1 overflow-y-auto p-4 sm:p-5">
        <div className="mx-auto max-w-xl space-y-4">
          {firstRun && (
            <div className="space-y-1 pb-2">
              <div className="text-lg font-semibold tracking-tight">Welcome to kitout</div>
              <div className="text-xs text-muted-foreground">
                Point kitout at the repo that holds your <span className="font-mono">kitout.yaml</span>
                , then pick which host this machine is. Nothing is changed until you review and
                apply.
              </div>
            </div>
          )}

          <Card className="gap-0 py-0">
            <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
              <CardTitle className="text-sm">Repo</CardTitle>
              <CardDescription className="text-xs">
                Your dotfiles repo, cloned on this machine.
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-3 p-4">
              <div className="flex gap-2">
                <Input
                  value={repo}
                  onChange={(e) => setRepo(e.target.value)}
                  onBlur={() => void loadHosts(repo)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") void loadHosts(repo);
                  }}
                  placeholder="~/dotfiles"
                  aria-label="Repo path"
                  className="min-w-0 flex-1 font-mono text-xs"
                />
                {inTauri && (
                  <Button size="sm" variant="outline" onClick={() => void pick()}>
                    <FolderOpen className="size-3.5" /> Choose…
                  </Button>
                )}
              </div>
              {missing && (
                <div className="space-y-2 border-t pt-3 text-xs">
                  <div className="text-muted-foreground">
                    <span className="font-mono">{repo}</span> does not exist yet. Clone your repo
                    into it.
                  </div>
                  <div className="flex gap-2">
                    <Input
                      value={gitUrl}
                      onChange={(e) => setGitUrl(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") void clone();
                      }}
                      placeholder="git@github.com:you/dotfiles.git"
                      aria-label="Git URL"
                      className="min-w-0 flex-1 font-mono text-xs"
                    />
                    <Button
                      size="sm"
                      onClick={() => void clone()}
                      disabled={!gitUrl.trim() || cloning}
                    >
                      <GitBranch className="size-3.5" />
                      {cloning ? "Cloning…" : "Clone"}
                    </Button>
                  </div>
                </div>
              )}
            </CardContent>
          </Card>

          <Card className="gap-0 py-0">
            <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
              <CardTitle className="text-sm">Host</CardTitle>
              <CardDescription className="text-xs">
                Which machine in the repo this is.
              </CardDescription>
            </CardHeader>
            <div className="space-y-1 p-2">
              {hosts.length === 0 ? (
                <div className="flex items-center gap-2 p-2 text-xs text-muted-foreground">
                  {loadingHosts && <Loader2 className="size-3.5 animate-spin" />}
                  <span>
                    {loadingHosts
                      ? "Looking for hosts…"
                      : missing
                        ? "Clone the repo to list its hosts."
                        : "Choose a repo first."}
                  </span>
                </div>
              ) : (
                hosts.map((h) => (
                  <button
                    key={h.name}
                    type="button"
                    onClick={() => setHost(h.name)}
                    className={cn(
                      "flex w-full flex-wrap items-center justify-between gap-x-2 gap-y-1 rounded-md border px-3 py-2 text-left text-xs outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
                      host === h.name
                        ? "border-primary bg-primary/5"
                        : "border-transparent hover:bg-accent/60",
                    )}
                  >
                    <span className="flex items-center gap-1.5 font-mono font-medium">
                      <Check
                        className={cn(
                          "size-3.5 text-primary",
                          host === h.name ? "opacity-100" : "opacity-0",
                        )}
                      />
                      {h.name}
                    </span>
                    <span className="truncate font-mono text-[11px] text-muted-foreground">
                      {h.profiles.join(" → ")}
                    </span>
                  </button>
                ))
              )}
            </div>
          </Card>

          {inTauri && !firstRun && <WebCard />}

          <Card className="gap-0 py-0">
            <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
              <CardTitle className="text-sm">Appearance</CardTitle>
              <CardDescription className="text-xs">
                Choose a theme, or follow your system preference.
              </CardDescription>
            </CardHeader>
            <CardContent className="p-4">
              <Tabs value={theme} onValueChange={setTheme}>
                <TabsList>
                  <TabsTrigger value="system" className="gap-1.5 text-xs">
                    <Monitor className="size-3.5" /> System
                  </TabsTrigger>
                  <TabsTrigger value="light" className="gap-1.5 text-xs">
                    <Sun className="size-3.5" /> Light
                  </TabsTrigger>
                  <TabsTrigger value="dark" className="gap-1.5 text-xs">
                    <Moon className="size-3.5" /> Dark
                  </TabsTrigger>
                </TabsList>
              </Tabs>
            </CardContent>
          </Card>

          {error && (
            <Alert variant="destructive">
              <TriangleAlert className="size-4" />
              <AlertDescription>{error}</AlertDescription>
            </Alert>
          )}

          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="min-w-0 truncate font-mono text-[11px] text-muted-foreground">
              Saved to {machine?.configPath}
            </span>
            <Button size="sm" onClick={() => void save()} disabled={!repo || !host || saving}>
              {saving ? "Saving…" : firstRun ? "Continue" : "Save"}
            </Button>
          </div>

          <div className="flex items-center justify-center gap-3 pt-4 text-xs text-muted-foreground">
            <span className="font-mono">kitout {machine?.version}</span>
            {!inTauri && (
              <button
                type="button"
                className="underline-offset-2 hover:text-foreground hover:underline"
                onClick={() => {
                  signOut();
                  location.reload();
                }}
              >
                Sign out
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
