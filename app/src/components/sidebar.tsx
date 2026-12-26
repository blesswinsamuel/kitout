import {
  Bot,
  FileStack,
  GitBranch,
  GitCompareArrows,
  KeyRound,
  LayoutDashboard,
  Package,
  Search,
  Server,
  Settings,
  Snowflake,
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
    <ShadcnSidebar className="select-none border-r border-sidebar-border">
      <SidebarHeader className="gap-2 p-3">
        {/* macOS overlay title bar clearance in Tauri */}
        {inTauri && <div data-tauri-drag-region className="h-6 shrink-0 max-md:hidden" />}
        <div data-tauri-drag-region className="flex items-center justify-between gap-2 px-1">
          <div data-tauri-drag-region className="min-w-0">
            <div
              data-tauri-drag-region
              className="flex items-center gap-2 text-sm font-semibold tracking-tight"
            >
              <span className="size-2 rounded-full bg-primary" />
              <span>kitout</span>
            </div>
            <div
              data-tauri-drag-region
              className="mt-0.5 flex items-center gap-1.5 truncate text-xs text-muted-foreground"
            >
              {host ? (
                <>
                  <span className="size-1.5 shrink-0 rounded-full bg-success-foreground" />
                  <span className="truncate font-mono text-[11px]">{host}</span>
                </>
              ) : (
                <span className="truncate text-[11px]">not set up</span>
              )}
            </div>
          </div>
        </div>
        <button
          type="button"
          onClick={() => {
            setOpenMobile(false);
            onOpenPalette();
          }}
          className="flex h-8 w-full items-center gap-2 rounded-md border bg-background/70 px-2.5 text-xs text-muted-foreground transition-colors hover:bg-accent hover:text-foreground md:h-7"
        >
          <Search className="size-3.5 shrink-0" />
          <span className="flex-1 text-left">Jump to…</span>
          <kbd className="hidden rounded border bg-muted px-1 py-0.5 font-mono text-[10px] text-muted-foreground sm:inline">
            ⌘K
          </kbd>
        </button>
      </SidebarHeader>

      <SidebarContent className="px-1.5">
        {groups.map((group, idx) => (
          <SidebarGroup key={group.label ?? idx} className="py-1.5">
            {group.label && (
              <SidebarGroupLabel className="h-6 px-2 text-[11px] font-medium uppercase tracking-wider text-muted-foreground/80">
                {group.label}
              </SidebarGroupLabel>
            )}
            <SidebarGroupContent>
              <SidebarMenu>
                {group.items.map((entry) => {
                  const Icon = entry.icon;
                  const active = view === entry.id;
                  return (
                    <SidebarMenuItem key={entry.id}>
                      <SidebarMenuButton
                        isActive={active}
                        onClick={() => navigate(entry.id)}
                        className="h-9 text-[13px] md:h-7.5 md:text-xs"
                      >
                        <Icon className="size-4" />
                        <span>{entry.label}</span>
                      </SidebarMenuButton>
                      {entry.id === "changes" && pending > 0 && (
                        <SidebarMenuBadge
                          className={cn(
                            "rounded-full px-1.5 text-[10px] font-medium tabular-nums",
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

      <SidebarFooter className="border-t border-sidebar-border p-2 pb-[max(0.5rem,env(safe-area-inset-bottom))]">
        <SidebarMenu>
          {gitRepo && (
            <SidebarMenuItem>
              <SidebarMenuButton
                isActive={view === "repo"}
                tooltip={repoChipTitle(gitRepo)}
                onClick={() => navigate("repo")}
                className="h-9 text-xs md:h-7.5"
              >
                <GitBranch className="size-3.5" />
                <span className="min-w-0 flex-1 truncate font-mono text-[11px]">
                  {gitRepo.detached ? "detached" : (gitRepo.branch ?? "HEAD")}
                </span>
                {gitRepo.ahead > 0 && (
                  <span className="tabular-nums text-[11px] text-muted-foreground">
                    ↑{gitRepo.ahead}
                  </span>
                )}
                {gitRepo.behind > 0 && (
                  <span className="tabular-nums text-[11px] text-warning-foreground">
                    ↓{gitRepo.behind}
                  </span>
                )}
                {gitRepo.changes.length > 0 ? (
                  <span className="shrink-0 font-medium tabular-nums text-[11px] text-warning-foreground">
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
              className="h-9 text-[13px] md:h-7.5 md:text-xs"
            >
              <Settings className="size-4" />
              <span>Settings</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarFooter>
    </ShadcnSidebar>
  );
}
