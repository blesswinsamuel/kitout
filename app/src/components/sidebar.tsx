import {
  Bot,
  FileStack,
  GitCompareArrows,
  KeyRound,
  LayoutDashboard,
  Package,
  RefreshCcw,
  Server,
  Settings,
  Snowflake,
} from "lucide-solid";
import { createSignal, For, Show, type JSX } from "solid-js";
import { cn } from "../lib/cn";

/**
 * Below `md` the sidebar is covered by the content, so it slides in as a
 * drawer. `PageHeader` renders the menu button that opens it.
 */
const [drawerOpen, setDrawerOpen] = createSignal(false);
export const toggleDrawer = () => setDrawerOpen(!drawerOpen());
export const closeDrawer = () => setDrawerOpen(false);

export type View =
  | "overview"
  | "changes"
  | "files"
  | "packages"
  | "nix"
  | "agents"
  | "secrets"
  | "updates"
  | "machines"
  | "settings";

const groups: { label?: string; items: { id: View; label: string; icon: () => JSX.Element }[] }[] = [
  {
    items: [
      { id: "overview", label: "Overview", icon: () => <LayoutDashboard /> },
      { id: "changes", label: "Changes", icon: () => <GitCompareArrows /> },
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
    items: [
      { id: "updates", label: "Updates", icon: () => <RefreshCcw /> },
      { id: "machines", label: "Machines", icon: () => <Server /> },
    ],
  },
];

export function Sidebar(props: {
  view: View;
  onSelect: (v: View) => void;
  host: string | null;
  pending: number;
  conflicts: number;
}) {
  const item = (id: View, label: string, icon: () => JSX.Element) => (
    <button
      type="button"
      onClick={() => {
        props.onSelect(id);
        closeDrawer();
      }}
      class={cn(
        "flex h-7 w-full items-center gap-2 rounded-md px-2 text-left text-[13px] transition-colors [&_svg]:size-4 [&_svg]:text-muted-foreground max-md:h-9 max-md:text-[14px]",
        props.view === id ? "bg-accent font-medium [&_svg]:text-foreground" : "hover:bg-accent/60",
      )}
    >
      {icon()}
      <span class="flex-1 truncate">{label}</span>
      <Show when={id === "changes" && props.pending > 0}>
        <span
          class={cn(
            "rounded-full px-1.5 text-[11px] leading-[18px] font-medium tabular-nums",
            props.conflicts > 0 ? "bg-conflict text-white" : "bg-primary text-primary-foreground",
          )}
        >
          {props.pending}
        </span>
      </Show>
    </button>
  );

  return (
    <>
      <Show when={drawerOpen()}>
        <div class="fixed inset-0 z-30 bg-black/40 md:hidden" onClick={closeDrawer} />
      </Show>
      <aside
        class={cn(
          "flex w-56 shrink-0 flex-col border-r border-sidebar-border bg-sidebar",
          "max-md:fixed max-md:inset-y-0 max-md:left-0 max-md:z-40 max-md:transition-transform max-md:duration-200 max-md:ease-out",
          drawerOpen() ? "max-md:translate-x-0" : "max-md:-translate-x-full",
        )}
      >
        <div data-tauri-drag-region class="h-12 shrink-0 max-md:h-8" />
        <div data-tauri-drag-region class="px-4 pb-3">
          <div data-tauri-drag-region class="text-[15px] font-semibold tracking-tight">
            loadout
          </div>
          <div data-tauri-drag-region class="truncate text-xs text-muted-foreground">
            {props.host ? `host · ${props.host}` : "not set up"}
          </div>
        </div>
        <nav class="flex-1 space-y-4 overflow-y-auto px-2">
          <For each={groups}>
            {(g) => (
              <div class="space-y-0.5">
                <Show when={g.label}>
                  <div class="px-2 pb-1 text-[11px] font-medium text-muted-foreground">{g.label}</div>
                </Show>
                <For each={g.items}>{(i) => item(i.id, i.label, i.icon)}</For>
              </div>
            )}
          </For>
        </nav>
        <div class="border-t border-sidebar-border p-2 pb-[max(0.5rem,env(safe-area-inset-bottom))]">
          {item("settings", "Settings", () => <Settings />)}
        </div>
      </aside>
    </>
  );
}
