import { useCallback, useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { useTheme } from "next-themes";
import {
  Copy,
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
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";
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
    <Card>
      <CardHeader>
        <CardTitle>Web UI</CardTitle>
        <CardDescription>
          Serve this UI to a browser on this machine, and through devyard.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-4">
        <div className="flex items-center justify-between gap-4">
          <Label htmlFor="web-enabled">Serve in a browser</Label>
          <Switch id="web-enabled" checked={enabled} onCheckedChange={setEnabled} />
        </div>
        <div className="flex items-center justify-between gap-4">
          <Label htmlFor="web-port">Port</Label>
          <Input
            id="web-port"
            value={port}
            onChange={(e) => setPort(e.target.value)}
            className="w-24 text-right font-mono"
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
            className="min-w-0 flex-1"
          />
          {status?.hasPassword && (
            <Button variant="outline" onClick={removePassword} disabled={busy}>
              Remove
            </Button>
          )}
        </div>
        <p className="text-sm text-muted-foreground">
          Without a password, anything that can reach the port sees the UI. The server listens on
          this machine only; devyard proxies it. Changing the password signs browsers out.
        </p>
        {error && (
          <Alert variant="destructive">
            <TriangleAlert />
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}
        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <span className="min-w-0 truncate font-mono text-xs text-muted-foreground">
            {status?.running ? status.url : "not running"}
          </span>
          <div className="flex gap-2">
            <Button
              variant="outline"
              onClick={openInBrowser}
              disabled={!status?.running || busy}
            >
              <ExternalLink /> Open
            </Button>
            <Button onClick={save} disabled={busy}>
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
      <div className="flex-1 overflow-y-auto p-4">
        <div className="mx-auto max-w-xl space-y-4">
          {firstRun && (
            <div className="space-y-1">
              <div className="text-lg font-semibold tracking-tight">Welcome to kitout</div>
              <div className="text-sm text-muted-foreground">
                Point kitout at the repo that holds your <span className="font-mono">kitout.yaml</span>
                , then pick which host this machine is. Nothing is changed until you review and
                apply.
              </div>
            </div>
          )}

          <Card>
            <CardHeader>
              <CardTitle>Repo</CardTitle>
              <CardDescription>Your dotfiles repo, cloned on this machine.</CardDescription>
            </CardHeader>
            <CardContent className="space-y-4">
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
                  className="min-w-0 flex-1 font-mono"
                />
                {inTauri && (
                  <Button variant="outline" onClick={() => void pick()}>
                    <FolderOpen /> Choose…
                  </Button>
                )}
              </div>
              {missing && (
                <div className="space-y-3 border-t pt-4">
                  <div className="text-sm text-muted-foreground">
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
                      className="min-w-0 flex-1 font-mono"
                    />
                    <Button
                      onClick={() => void clone()}
                      disabled={!gitUrl.trim() || cloning}
                    >
                      <GitBranch />
                      {cloning ? "Cloning…" : "Clone"}
                    </Button>
                  </div>
                </div>
              )}
            </CardContent>
          </Card>

          <Card className="overflow-hidden pb-0">
            <CardHeader>
              <CardTitle>Host</CardTitle>
              <CardDescription>Which machine in the repo this is.</CardDescription>
            </CardHeader>
            {hosts.length === 0 ? (
              <div className="flex items-center gap-2 border-t px-4 py-3 text-xs text-muted-foreground">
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
              <RadioGroup
                value={host}
                onValueChange={(next) => setHost(next)}
                className="gap-0 divide-y border-t"
              >
                {hosts.map((h) => {
                  const id = `host-${h.name}`;
                  const selected = host === h.name;
                  return (
                    <label
                      key={h.name}
                      htmlFor={id}
                      className={cn(
                        "flex cursor-pointer items-start gap-3 px-4 py-2.5 transition-colors",
                        selected ? "bg-accent/60" : "hover:bg-muted/50",
                      )}
                    >
                      <RadioGroupItem id={id} value={h.name} className="mt-0.5 shrink-0" />
                      <div className="min-w-0 flex-1">
                        <div className="font-mono text-xs font-medium text-foreground">
                          {h.name}
                        </div>
                        <div className="mt-0.5 font-mono text-xs break-words text-muted-foreground">
                          {h.profiles.join(" → ")}
                        </div>
                      </div>
                    </label>
                  );
                })}
              </RadioGroup>
            )}
          </Card>

          {inTauri && !firstRun && <WebCard />}

          {!firstRun && repo && host && (
            <Card>
              <CardHeader>
                <CardTitle>New machine bootstrap</CardTitle>
                <CardDescription>
                  Copyable CLI command to point a fresh machine at this repo and host.
                </CardDescription>
              </CardHeader>
              <CardContent className="flex items-start gap-2">
                <pre className="min-w-0 flex-1 overflow-x-auto rounded-md border bg-muted/50 px-2.5 py-2 font-mono text-xs">
                  {`kitout use ${repo} ${host} && kitout doctor && kitout plan`}
                </pre>
                <Button
                  size="icon"
                  variant="outline"
                  aria-label="Copy bootstrap command"
                  title="Copy command"
                  onClick={() => {
                    const cmd = `kitout use ${repo} ${host} && kitout doctor && kitout plan`;
                    void navigator.clipboard
                      ?.writeText(cmd)
                      .then(() => toast.success("Copied bootstrap command."))
                      .catch(() => toast.error("Could not access clipboard."));
                  }}
                >
                  <Copy />
                </Button>
              </CardContent>
            </Card>
          )}

          <Card>
            <CardHeader>
              <CardTitle>Appearance</CardTitle>
              <CardDescription>Choose a theme, or follow your system preference.</CardDescription>
            </CardHeader>
            <CardContent>
              <Tabs value={theme} onValueChange={setTheme}>
                <TabsList>
                  <TabsTrigger value="system">
                    <Monitor /> System
                  </TabsTrigger>
                  <TabsTrigger value="light">
                    <Sun /> Light
                  </TabsTrigger>
                  <TabsTrigger value="dark">
                    <Moon /> Dark
                  </TabsTrigger>
                </TabsList>
              </Tabs>
            </CardContent>
          </Card>

          {error && (
            <Alert variant="destructive">
              <TriangleAlert />
              <AlertDescription>{error}</AlertDescription>
            </Alert>
          )}

          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="min-w-0 truncate font-mono text-xs text-muted-foreground">
              Saved to {machine?.configPath}
            </span>
            <Button onClick={() => void save()} disabled={!repo || !host || saving}>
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
