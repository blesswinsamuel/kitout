import {
  Bot,
  FileStack,
  GitBranch,
  GitCompareArrows,
  KeyRound,
  LayoutDashboard,
  Package,
  Server,
  Settings,
  Snowflake,
} from "lucide-solid";
import { createEffect, createSignal, For, onCleanup, onMount, Show, type JSX } from "solid-js";
import type { RepoStatus } from "../lib/api";
import type { View } from "../lib/routes";
import { cn } from "../lib/utils";

/**
 * Below `md` the sidebar is covered by the content, so it slides in as a
 * drawer. `PageHeader` renders the menu button that opens it.
 */
const [drawerOpen, setDrawerOpen] = createSignal(false);
export const toggleDrawer = () => setDrawerOpen(!drawerOpen());
export const closeDrawer = () => setDrawerOpen(false);

const groups: { label?: string; items: { id: View; label: string; icon: () => JSX.Element }[] }[] = [
  {
    items: [
      { id: "overview", label: "Overview", icon: () => <LayoutDashboard /> },
      { id: "changes", label: "Changes", icon: () => <GitCompareArrows /> },
      { id: "repo", label: "Repo", icon: () => <GitBranch /> },
    ],
  },
  {
    label: "Manage",
    items: [
      { id: "files", label: "Files", icon: () => <FileStack /> },
      { id: "packages", label: "Packages", icon: () => <Package /> },
      { id: "nix", label: "Nix", icon: () => <Snowflake /> },
      { id: "agents", label: "AI agents", icon: () => <Bot /> },
      { id: "secrets", label: "Secrets", icon: () => <KeyRound /> },
    ],
  },
  {
    label: "Fleet",
    items: [{ id: "machines", label: "Machines", icon: () => <Server /> }],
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

export function Sidebar(props: {
  view: View;
  onSelect: (v: View) => void;
  host: string | null;
  pending: number;
  conflicts: number;
  repo: RepoStatus | null;
}) {
  onMount(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") closeDrawer();
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => window.removeEventListener("keydown", onKey));
  });

  // A new view (for example from browser back) should not leave the drawer open.
  createEffect(() => {
    props.view;
    closeDrawer();
  });

  const gitRepo = () => (props.repo?.isGit ? props.repo : null);

  const item = (id: View, label: string, icon: () => JSX.Element) => {
    const active = () => props.view === id;
    return (
      <button
        type="button"
        aria-current={active() ? "page" : undefined}
        onClick={() => {
          props.onSelect(id);
          closeDrawer();
        }}
        class={cn(
          "group flex h-7 w-full items-center gap-2 rounded-md px-2 text-left outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring [&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:text-muted-foreground max-md:h-9 max-md:text-sm",
          active()
            ? "bg-accent font-medium text-accent-foreground [&_svg]:text-foreground"
            : "text-sidebar-foreground hover:bg-accent/60",
        )}
      >
        {icon()}
        <span class="flex-1 truncate">{label}</span>
        <Show when={id === "changes" && props.pending > 0}>
          <span
            class={cn(
              "rounded-full px-1.5 text-xs leading-normal font-medium tabular-nums",
              props.conflicts > 0
                ? "bg-conflict text-white"
                : "bg-primary text-primary-foreground",
            )}
          >
            {props.pending}
          </span>
        </Show>
      </button>
    );
  };

  return (
    <>
      <Show when={drawerOpen()}>
        <div
          class="fixed inset-0 z-30 bg-black/40 md:hidden animate-in fade-in-0 duration-150"
          onClick={closeDrawer}
        />
      </Show>
      <aside
        class={cn(
          "flex w-56 shrink-0 flex-col border-r border-sidebar-border bg-sidebar",
          "max-md:fixed max-md:inset-y-0 max-md:left-0 max-md:z-40 max-md:shadow-xl max-md:transition-transform max-md:duration-200 max-md:ease-out",
          drawerOpen() ? "max-md:translate-x-0" : "max-md:-translate-x-full",
        )}
      >
        <div data-tauri-drag-region class="h-12 shrink-0 max-md:h-8" />
        <div data-tauri-drag-region class="px-4 pb-3">
          <div data-tauri-drag-region class="text-base font-semibold tracking-tight">
            kitout
          </div>
          <div data-tauri-drag-region class="flex items-center gap-1.5 truncate text-xs text-muted-foreground">
            <Show when={props.host} fallback={<span class="truncate">not set up</span>}>
              {(host) => (
                <>
                  <span class="size-1.5 shrink-0 rounded-full bg-success-foreground" />
                  <span class="truncate font-mono text-xs">{host()}</span>
                </>
              )}
            </Show>
          </div>
        </div>
        <nav aria-label="Main" class="flex-1 space-y-4 overflow-y-auto px-2">
          <For each={groups}>
            {(group) => (
              <div class="space-y-0.5">
                <Show when={group.label}>
                  <div class="px-2 pt-1 pb-0.5 text-xs font-medium tracking-wide text-muted-foreground">
                    {group.label}
                  </div>
                </Show>
                <For each={group.items}>{(entry) => item(entry.id, entry.label, entry.icon)}</For>
              </div>
            )}
          </For>
        </nav>
        <div class="space-y-0.5 border-t border-sidebar-border p-2 pb-[max(0.5rem,env(safe-area-inset-bottom))]">
          <Show when={gitRepo()}>
            {(repo) => (
              <button
                type="button"
                title={repoChipTitle(repo())}
                onClick={() => {
                  props.onSelect("repo");
                  closeDrawer();
                }}
                class={cn(
                  "flex h-7 w-full items-center gap-2 rounded-md px-2 text-left text-xs outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring [&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:text-muted-foreground max-md:h-9",
                  props.view === "repo"
                    ? "bg-accent font-medium text-accent-foreground [&_svg]:text-foreground"
                    : "text-sidebar-foreground hover:bg-accent/60",
                )}
              >
                <GitBranch />
                <span class="min-w-0 flex-1 truncate font-mono">
                  {repo().detached ? "detached" : (repo().branch ?? "HEAD")}
                </span>
                <Show when={repo().ahead > 0}>
                  <span class="tabular-nums text-muted-foreground">↑{repo().ahead}</span>
                </Show>
                <Show when={repo().behind > 0}>
                  <span class="tabular-nums text-warning-foreground">↓{repo().behind}</span>
                </Show>
                <Show
                  when={repo().changes.length > 0}
                  fallback={<span class="size-1.5 shrink-0 rounded-full bg-success-foreground" />}
                >
                  <span class="shrink-0 font-medium tabular-nums text-warning-foreground">
                    {repo().changes.length}
                  </span>
                </Show>
              </button>
            )}
          </Show>
          {item("settings", "Settings", () => <Settings />)}
        </div>
      </aside>
    </>
  );
}
