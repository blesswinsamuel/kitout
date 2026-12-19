import { For, Show } from "solid-js";
import { cn } from "../../lib/cn";

export interface Tab {
  id: string;
  label: string;
  count?: number;
  /** Highlights the count when the tab holds something that needs attention. */
  alert?: boolean;
}

/** A second-level tab strip: smaller, segmented, sits under the main tabs. */
export function SegmentedTabs(props: { tabs: Tab[]; value: string | null; onChange: (id: string) => void }) {
  return (
    <div class="flex shrink-0 items-center overflow-x-auto border-b px-2 py-1.5">
      <div role="tablist" class="flex shrink-0 items-center gap-0.5 rounded-md bg-muted p-0.5">
        <For each={props.tabs}>
          {(tab) => {
            const selected = () => props.value === tab.id;
            return (
              <button
                type="button"
                role="tab"
                aria-selected={selected()}
                onClick={() => props.onChange(tab.id)}
                class={cn(
                  "flex h-6 items-center gap-1 rounded px-2 text-xs whitespace-nowrap transition-colors max-sm:h-8 max-sm:px-3",
                  selected()
                    ? "bg-background font-medium text-foreground shadow-xs"
                    : "text-muted-foreground hover:text-foreground",
                )}
              >
                {tab.label}
                <Show when={tab.count !== undefined}>
                  <span
                    class={cn(
                      "text-[11px] tabular-nums",
                      tab.alert ? "text-warning" : "text-muted-foreground",
                    )}
                  >
                    {tab.count}
                  </span>
                </Show>
              </button>
            );
          }}
        </For>
      </div>
    </div>
  );
}

export function Tabs(props: { tabs: Tab[]; value: string | null; onChange: (id: string) => void }) {
  return (
    <div role="tablist" class="flex shrink-0 items-center gap-0.5 overflow-x-auto border-b px-2">
      <For each={props.tabs}>
        {(tab) => {
          const selected = () => props.value === tab.id;
          return (
            <button
              type="button"
              role="tab"
              aria-selected={selected()}
              onClick={() => props.onChange(tab.id)}
              class={cn(
                "-mb-px flex h-9 shrink-0 items-center gap-1.5 border-b-2 px-2 text-[13px] whitespace-nowrap transition-colors max-sm:h-10 max-sm:px-3",
                selected()
                  ? "border-primary font-medium text-foreground"
                  : "border-transparent text-muted-foreground hover:text-foreground",
              )}
            >
              {tab.label}
              <Show when={tab.count !== undefined}>
                <span
                  class={cn(
                    "rounded px-1 text-[11px] leading-[16px] font-medium tabular-nums",
                    tab.alert
                      ? "bg-warning/15 text-warning"
                      : selected()
                        ? "bg-accent text-foreground"
                        : "bg-muted text-muted-foreground",
                  )}
                >
                  {tab.count}
                </span>
              </Show>
            </button>
          );
        }}
      </For>
    </div>
  );
}
