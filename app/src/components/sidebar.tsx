import {
  Bot,
  FileStack,
  GitBranch,
  GitCompareArrows,
  History,
  KeyRound,
  LayoutDashboard,
  Package,
  Search,
  Server,
  Settings,
  Snowflake,
  Stethoscope,
  type LucideIcon,
} from "lucide-react";
import {
  Sidebar as ShadcnSidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  useSidebar,
} from "@/components/ui/sidebar";
import { inTauri, type RepoStatus } from "@/lib/api";
import type { View } from "@/lib/routes";
import { cn } from "@/lib/utils";

const groups: {
  label?: string;
  items: { id: View; label: string; icon: LucideIcon }[];
}[] = [
  {
    items: [
      { id: "overview", label: "Overview", icon: LayoutDashboard },
      { id: "changes", label: "Changes", icon: GitCompareArrows },
      { id: "repo", label: "Repo", icon: GitBranch },
    ],
  },
  {
    label: "Manage",
    items: [
      { id: "files", label: "Files", icon: FileStack },
      { id: "packages", label: "Packages", icon: Package },
      { id: "nix", label: "Nix", icon: Snowflake },
      { id: "agents", label: "AI agents", icon: Bot },
      { id: "secrets", label: "Secrets", icon: KeyRound },
      { id: "backups", label: "Backups", icon: History },
      { id: "doctor", label: "Doctor", icon: Stethoscope },
    ],
  },
  {
    label: "Fleet",
    items: [{ id: "machines", label: "Machines", icon: Server }],
  },
];

function repoChipTitle(repo: RepoStatus): string {
  const parts = [repo.detached ? "detached HEAD" : (repo.branch ?? "unknown branch")];
  if (repo.upstream) {
    parts.push(`tracks ${repo.upstream}`);
    parts.push(`${repo.ahead} ahead, ${repo.behind} behind`);
  }
  parts.push(
    repo.changes.length === 0
      ? "clean"
      : `${repo.changes.length} uncommitted change${repo.changes.length === 1 ? "" : "s"}`,
  );
  return parts.join(" · ");
}

export function AppSidebar({
  view,
  onSelect,
  onOpenPalette,
  host,
  pending,
  conflicts,
  repo,
}: {
  view: View;
  onSelect: (v: View) => void;
  onOpenPalette: () => void;
  host: string | null;
  pending: number;
  conflicts: number;
  repo: RepoStatus | null;
}) {
  const { setOpenMobile } = useSidebar();
  const gitRepo = repo?.isGit ? repo : null;

  const navigate = (next: View) => {
    onSelect(next);
    setOpenMobile(false);
  };

  return (
    <ShadcnSidebar className="select-none">
      <SidebarHeader>
        {inTauri && <div data-tauri-drag-region className="h-6 shrink-0 max-md:hidden" />}
        <div data-tauri-drag-region className="flex flex-col gap-0.5 px-2 py-1">
          <div
            data-tauri-drag-region
            className="flex items-center gap-2 text-sm font-semibold tracking-tight"
          >
            <span className="size-2 rounded-full bg-primary" />
            <span>kitout</span>
          </div>
          <div
            data-tauri-drag-region
            className="flex items-center gap-1.5 truncate text-xs text-muted-foreground"
          >
            {host ? (
              <>
                <span className="size-1.5 shrink-0 rounded-full bg-success-foreground" />
                <span className="truncate font-mono">{host}</span>
              </>
            ) : (
              <span>not set up</span>
            )}
          </div>
        </div>
        <button
          type="button"
          onClick={() => {
            setOpenMobile(false);
            onOpenPalette();
          }}
          className="flex h-8 w-full items-center gap-2 rounded-md border bg-background px-2.5 text-sm text-muted-foreground shadow-xs transition-colors hover:bg-accent hover:text-accent-foreground"
        >
          <Search className="size-3.5 shrink-0" />
          <span className="flex-1 text-left">Search…</span>
          <kbd className="hidden rounded border bg-muted px-1 font-mono text-xs text-muted-foreground sm:inline">
            ⌘K
          </kbd>
        </button>
      </SidebarHeader>

      <SidebarContent>
        {groups.map((group, idx) => (
          <SidebarGroup key={group.label ?? idx}>
            {group.label && <SidebarGroupLabel>{group.label}</SidebarGroupLabel>}
            <SidebarGroupContent>
              <SidebarMenu>
                {group.items.map((entry) => {
                  const Icon = entry.icon;
                  return (
                    <SidebarMenuItem key={entry.id}>
                      <SidebarMenuButton
                        isActive={view === entry.id}
                        onClick={() => navigate(entry.id)}
                      >
                        <Icon />
                        <span>{entry.label}</span>
                      </SidebarMenuButton>
                      {entry.id === "changes" && pending > 0 && (
                        <SidebarMenuBadge
                          className={cn(
                            "rounded-full tabular-nums",
                            conflicts > 0
                              ? "bg-conflict text-white"
                              : "bg-primary text-primary-foreground",
                          )}
                        >
                          {pending}
                        </SidebarMenuBadge>
                      )}
                    </SidebarMenuItem>
                  );
                })}
              </SidebarMenu>
            </SidebarGroupContent>
          </SidebarGroup>
        ))}
      </SidebarContent>

      <SidebarFooter className="border-t pb-[max(0.5rem,env(safe-area-inset-bottom))]">
        <SidebarMenu>
          {gitRepo && (
            <SidebarMenuItem>
              <SidebarMenuButton
                isActive={view === "repo"}
                tooltip={repoChipTitle(gitRepo)}
                onClick={() => navigate("repo")}
              >
                <GitBranch />
                <span className="min-w-0 flex-1 truncate font-mono text-xs">
                  {gitRepo.detached ? "detached" : (gitRepo.branch ?? "HEAD")}
                </span>
                {gitRepo.ahead > 0 && (
                  <span className="text-xs tabular-nums text-muted-foreground">
                    ↑{gitRepo.ahead}
                  </span>
                )}
                {gitRepo.behind > 0 && (
                  <span className="text-xs tabular-nums text-warning-foreground">
                    ↓{gitRepo.behind}
                  </span>
                )}
                {gitRepo.changes.length > 0 ? (
                  <span className="shrink-0 text-xs font-medium tabular-nums text-warning-foreground">
                    {gitRepo.changes.length}
                  </span>
                ) : (
                  <span className="size-1.5 shrink-0 rounded-full bg-success-foreground" />
                )}
              </SidebarMenuButton>
            </SidebarMenuItem>
          )}
          <SidebarMenuItem>
            <SidebarMenuButton
              isActive={view === "settings"}
              onClick={() => navigate("settings")}
            >
              <Settings />
              <span>Settings</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarFooter>
    </ShadcnSidebar>
  );
}
