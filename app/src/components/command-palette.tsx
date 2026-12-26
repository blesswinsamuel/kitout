import { useEffect } from "react";
import { useTheme } from "next-themes";
import {
  Bot,
  FileStack,
  GitBranch,
  GitCompareArrows,
  KeyRound,
  LayoutDashboard,
  Monitor,
  Moon,
  Package,
  RefreshCcw,
  Server,
  Settings,
  Snowflake,
  Sun,
  Terminal,
} from "lucide-react";
import {
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandSeparator,
} from "@/components/ui/command";
import { jobs, useJobs } from "@/lib/jobs";
import type { View } from "@/lib/routes";

const navItems: { id: View; label: string; keywords: string[]; icon: typeof LayoutDashboard }[] = [
  { id: "overview", label: "Overview", keywords: ["home", "dashboard", "summary"], icon: LayoutDashboard },
  { id: "changes", label: "Changes", keywords: ["plan", "diff", "apply", "conflicts"], icon: GitCompareArrows },
  { id: "repo", label: "Repo", keywords: ["git", "branch", "status"], icon: GitBranch },
  { id: "files", label: "Files", keywords: ["dotfiles", "symlinks", "templates"], icon: FileStack },
  { id: "packages", label: "Packages", keywords: ["brew", "homebrew", "mise", "mas"], icon: Package },
  { id: "nix", label: "Nix", keywords: ["flake", "darwin", "generations"], icon: Snowflake },
  { id: "agents", label: "AI agents", keywords: ["claude", "codex", "opencode", "mcp", "skills", "providers"], icon: Bot },
  { id: "secrets", label: "Secrets", keywords: ["keychain", "1password", "dotenv", "api key"], icon: KeyRound },
  { id: "machines", label: "Machines", keywords: ["fleet", "ssh", "remote"], icon: Server },
  { id: "settings", label: "Settings", keywords: ["host", "repo", "web ui", "config"], icon: Settings },
];

export function CommandPalette({
  open,
  onOpenChange,
  onSelectView,
  onRefresh,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSelectView: (view: View) => void;
  onRefresh: () => void;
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

  return (
    <CommandDialog open={open} onOpenChange={onOpenChange}>
      <CommandInput placeholder="Jump to a view or run an action…" />
      <CommandList>
        <CommandEmpty>No matching commands.</CommandEmpty>
        <CommandGroup heading="Navigate">
          {navItems.map((item) => {
            const Icon = item.icon;
            return (
              <CommandItem
                key={item.id}
                value={`${item.label} ${item.keywords.join(" ")}`}
                onSelect={() => run(() => onSelectView(item.id))}
              >
                <Icon className="size-4" />
                <span>{item.label}</span>
              </CommandItem>
            );
          })}
        </CommandGroup>
        <CommandSeparator />
        <CommandGroup heading="Actions">
          <CommandItem onSelect={() => run(onRefresh)}>
            <RefreshCcw className="size-4" />
            <span>Refresh plan &amp; repo status</span>
          </CommandItem>
          {currentJob && (
            <CommandItem onSelect={() => run(() => jobs.setLogOpen(true))}>
              <Terminal className="size-4" />
              <span>Open job log ({currentJob.label})</span>
            </CommandItem>
          )}
        </CommandGroup>
        <CommandSeparator />
        <CommandGroup heading="Appearance">
          <CommandItem onSelect={() => run(() => setTheme("light"))}>
            <Sun className="size-4" />
            <span>Theme: Light</span>
          </CommandItem>
          <CommandItem onSelect={() => run(() => setTheme("dark"))}>
            <Moon className="size-4" />
            <span>Theme: Dark</span>
          </CommandItem>
          <CommandItem onSelect={() => run(() => setTheme("system"))}>
            <Monitor className="size-4" />
            <span>Theme: Follow system</span>
          </CommandItem>
        </CommandGroup>
      </CommandList>
    </CommandDialog>
  );
}
