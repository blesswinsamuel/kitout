import { Menu } from "lucide-solid";
import type { JSX } from "solid-js";
import { toggleDrawer } from "./sidebar";

/** The top bar of a page. Doubles as the window drag region. */
export function PageHeader(props: { title: string; subtitle?: string; children?: JSX.Element }) {
  return (
    <header
      data-tauri-drag-region
      class="flex h-12 shrink-0 items-center justify-between gap-4 border-b px-3 max-sm:h-auto max-sm:min-h-12 max-sm:flex-wrap max-sm:gap-x-3 max-sm:gap-y-2 max-sm:py-2 sm:px-4"
    >
      <div data-tauri-drag-region class="flex min-w-0 flex-1 items-center gap-2 sm:items-baseline">
        <button
          type="button"
          aria-label="Open menu"
          onClick={toggleDrawer}
          class="-ml-1 flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground md:hidden"
        >
          <Menu class="size-4" />
        </button>
        <h1 data-tauri-drag-region class="text-[13px] font-semibold">
          {props.title}
        </h1>
        {props.subtitle && (
          <span data-tauri-drag-region class="truncate text-xs text-muted-foreground">
            {props.subtitle}
          </span>
        )}
      </div>
      <div class="flex items-center gap-1.5">{props.children}</div>
    </header>
  );
}

export function EmptyState(props: { icon: JSX.Element; title: string; children?: JSX.Element }) {
  return (
    <div class="flex h-full flex-col items-center justify-center gap-2 p-8 text-center">
      <div class="text-muted-foreground [&_svg]:size-8">{props.icon}</div>
      <div class="text-sm font-medium">{props.title}</div>
      <div class="max-w-sm text-xs text-muted-foreground">{props.children}</div>
    </div>
  );
}
