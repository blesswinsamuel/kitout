import { For, Show } from "solid-js";
import { cn } from "../../lib/cn";

export interface Tab {
  id: string;
  label: string;
  count?: number;
  /** Highlights the count when the tab holds something that needs attention. */
  alert?: boolean;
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
                "-mb-px flex h-9 shrink-0 items-center gap-1.5 border-b-2 px-2 text-[13px] whitespace-nowrap transition-colors",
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
