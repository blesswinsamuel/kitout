import { Menu } from "lucide-solid";
import { Show, type JSX } from "solid-js";
import { Button } from "./ui/button";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "./ui/empty";
import { toggleDrawer } from "./sidebar";

/** The top bar of a page. Doubles as the window drag region. */
export function PageHeader(props: { title: string; subtitle?: string; children?: JSX.Element }) {
  return (
    <header
      data-tauri-drag-region
      class="flex h-12 shrink-0 items-center justify-between gap-4 border-b px-3 max-sm:h-auto max-sm:min-h-12 max-sm:flex-wrap max-sm:gap-x-3 max-sm:gap-y-2 max-sm:py-2 sm:px-4"
    >
      <div data-tauri-drag-region class="flex min-w-0 flex-1 items-center gap-2 sm:items-baseline">
        <Button
          variant="ghost"
          size="icon"
          aria-label="Open menu"
          onClick={toggleDrawer}
          class="-ml-1 md:hidden"
        >
          <Menu />
        </Button>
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
    <Empty class="h-full p-8">
      <EmptyHeader class="gap-2">
        <EmptyMedia variant="icon">{props.icon}</EmptyMedia>
        <EmptyTitle>{props.title}</EmptyTitle>
        <Show when={props.children}>
          <EmptyDescription>{props.children}</EmptyDescription>
        </Show>
      </EmptyHeader>
    </Empty>
  );
}
