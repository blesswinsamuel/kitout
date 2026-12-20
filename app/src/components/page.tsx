import { AlertTriangle, Loader2, Menu } from "lucide-solid";
import { Show, type JSX } from "solid-js";
import { cn } from "../lib/utils";
import { toggleDrawer } from "./sidebar";
import { Button } from "./ui/button";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "./ui/empty";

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
      <Show when={props.children}>
        <div class="flex shrink-0 items-center gap-1.5">{props.children}</div>
      </Show>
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

export function LoadingState(props: { label?: string; class?: string }) {
  return (
    <div
      class={cn(
        "flex h-full min-h-0 w-full flex-1 flex-col items-center justify-center gap-2 p-8 text-xs text-muted-foreground",
        props.class,
      )}
    >
      <Loader2 class="size-4 animate-spin" />
      <span>{props.label ?? "Loading…"}</span>
    </div>
  );
}

export function ErrorState(props: {
  icon?: JSX.Element;
  title: string;
  message?: string;
  action?: JSX.Element;
}) {
  return (
    <EmptyState icon={props.icon ?? <AlertTriangle />} title={props.title}>
      <div class="space-y-3">
        <Show when={props.message}>
          <p class="selectable font-mono break-words">{props.message}</p>
        </Show>
        {props.action}
      </div>
    </EmptyState>
  );
}
