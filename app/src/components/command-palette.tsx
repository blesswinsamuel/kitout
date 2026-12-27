import { useEffect } from "react";
import { useTheme } from "next-themes";
import {
  Bot,
  DownloadCloud,
  FileStack,
  FileText,
  GitBranch,
  GitCompareArrows,
  History,
  KeyRound,
  LayoutDashboard,
  Monitor,
  Moon,
  Package,
  RefreshCcw,
  Server,
  Settings,
  Snowflake,
  Stethoscope,
  Sun,
  Terminal,
} from "lucide-react";
import { toast } from "sonner";
import {
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandSeparator,
} from "@/components/ui/command";
import { api, errorMessage, type Plan, type RepoStatus } from "@/lib/api";
import { jobs, useJobs } from "@/lib/jobs";
import type { View } from "@/lib/routes";

const navItems: { id: View; label: string; keywords: string[]; icon: typeof LayoutDashboard }[] = [
  { id: "overview", label: "Overview", keywords: ["home", "dashboard", "summary"], icon: LayoutDashboard },
  { id: "changes", label: "Changes", keywords: ["plan", "diff", "apply", "conflicts"], icon: GitCompareArrows },
  { id: "repo", label: "Repo", keywords: ["git", "branch", "status", "commits"], icon: GitBranch },
  { id: "files", label: "Files", keywords: ["dotfiles", "symlinks", "templates"], icon: FileStack },
  { id: "packages", label: "Packages", keywords: ["brew", "homebrew", "mise", "mas"], icon: Package },
  { id: "nix", label: "Nix", keywords: ["flake", "darwin", "generations"], icon: Snowflake },
  { id: "agents", label: "AI agents", keywords: ["claude", "codex", "opencode", "mcp", "skills", "providers"], icon: Bot },
  { id: "secrets", label: "Secrets", keywords: ["keychain", "1password", "dotenv", "api key"], icon: KeyRound },
  { id: "backups", label: "Backups", keywords: ["history", "restore", "rollback"], icon: History },
  { id: "doctor", label: "Doctor", keywords: ["health", "check", "prereqs", "symlinks", "orphans"], icon: Stethoscope },
  { id: "machines", label: "Machines", keywords: ["fleet", "ssh", "remote"], icon: Server },
  { id: "settings", label: "Settings", keywords: ["host", "repo", "web ui", "config"], icon: Settings },
];

export function CommandPalette({
  open,
  onOpenChange,
  onSelectView,
  onRefresh,
  plan,
  repo,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSelectView: (view: View) => void;
  onRefresh: () => void;
  plan?: Plan;
  repo?: RepoStatus | null;
}) {
  const { setTheme } = useTheme();
  const { current: currentJob } = useJobs();

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        onOpenChange(!open);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onOpenChange]);

  const run = (fn: () => void) => {
    onOpenChange(false);
    fn();
  };

  const fetchRepo = () => {
    void api
      .repoFetch()
      .then(() => {
        toast.success("Fetched remote refs.");
        onRefresh();
      })
      .catch((e) => toast.error(errorMessage(e)));
  };

  const files = (plan?.items ?? [])
    .filter((i) => i.source || i.mode === "generated" || i.mode === "merge")
    .slice(0, 40);
  const packages = (plan?.packages ?? []).slice(0, 40);

  return (
    <CommandDialog open={open} onOpenChange={onOpenChange}>
      <CommandInput placeholder="Jump to a view, file, package, or action…" />
      <CommandList>
        <CommandEmpty>No matching commands or items.</CommandEmpty>
        <CommandGroup heading="Navigate">
          {navItems.map((item) => {
            const Icon = item.icon;
            return (
              <CommandItem
                key={item.id}
                value={`nav ${item.label} ${item.keywords.join(" ")}`}
                onSelect={() => run(() => onSelectView(item.id))}
              >
                <Icon />
                <span>{item.label}</span>
              </CommandItem>
            );
          })}
        </CommandGroup>
        <CommandSeparator />
        <CommandGroup heading="Actions">
          <CommandItem value="action refresh plan status" onSelect={() => run(onRefresh)}>
            <RefreshCcw />
            <span>Refresh plan &amp; repo status</span>
          </CommandItem>
          {repo?.isGit && repo.upstream && !repo.detached && (
            <CommandItem value="action git fetch repo" onSelect={() => run(fetchRepo)}>
              <DownloadCloud />
              <span>Git fetch ({repo.upstream})</span>
            </CommandItem>
          )}
          {currentJob && (
            <CommandItem
              value={`action job log ${currentJob.label}`}
              onSelect={() => run(() => jobs.setLogOpen(true))}
            >
              <Terminal />
              <span>Open job log ({currentJob.label})</span>
            </CommandItem>
          )}
        </CommandGroup>
        {files.length > 0 && (
          <>
            <CommandSeparator />
            <CommandGroup heading="Files">
              {files.map((file) => (
                <CommandItem
                  key={file.id}
                  value={`file ${file.target} ${file.source ?? ""}`}
                  onSelect={() => run(() => onSelectView(file.action === "ok" ? "files" : "changes"))}
                >
                  <FileText />
                  <span className="truncate font-mono">{file.target}</span>
                </CommandItem>
              ))}
            </CommandGroup>
          </>
        )}
        {packages.length > 0 && (
          <>
            <CommandSeparator />
            <CommandGroup heading="Packages">
              {packages.map((pkg) => (
                <CommandItem
                  key={pkg.id}
                  value={`package ${pkg.name} ${pkg.displayName ?? ""} ${pkg.kind}`}
                  onSelect={() => run(() => onSelectView("packages"))}
                >
                  <Package />
                  <span className="truncate">{pkg.displayName ?? pkg.name}</span>
                  <span className="ml-auto font-mono text-muted-foreground">{pkg.kind}</span>
                </CommandItem>
              ))}
            </CommandGroup>
          </>
        )}
        <CommandSeparator />
        <CommandGroup heading="Appearance">
          <CommandItem value="theme light" onSelect={() => run(() => setTheme("light"))}>
            <Sun />
            <span>Theme: Light</span>
          </CommandItem>
          <CommandItem value="theme dark" onSelect={() => run(() => setTheme("dark"))}>
            <Moon />
            <span>Theme: Dark</span>
          </CommandItem>
          <CommandItem value="theme system" onSelect={() => run(() => setTheme("system"))}>
            <Monitor />
            <span>Theme: Follow system</span>
          </CommandItem>
        </CommandGroup>
      </CommandList>
    </CommandDialog>
  );
}
