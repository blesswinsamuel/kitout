import type { JSX } from "solid-js";
import { For, Show } from "solid-js";
import type { ExistingProvider, HarnessEntry } from "../../lib/api";
import { entryMeta } from "../../lib/agents";
import { cn } from "../../lib/utils";
import { ToneBadge } from "../tone-badge";
import { Badge } from "../ui/badge";
import { Switch as ToggleSwitch } from "../ui/switch";

export function Field(props: {
  label: string;
  hint?: JSX.Element;
  children: JSX.Element;
  class?: string;
}) {
  return (
    <div class={cn("space-y-1.5", props.class)}>
      <span class="block text-[11px] font-medium text-muted-foreground">{props.label}</span>
      {props.children}
      <Show when={props.hint}>
        <span class="block text-[11px] text-muted-foreground">{props.hint}</span>
      </Show>
    </div>
  );
}

export function Toggle(props: {
  checked: boolean;
  onChange: (on: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <ToggleSwitch
      size="sm"
      checked={props.checked}
      onChange={props.onChange}
      disabled={props.disabled}
      aria-label={props.label}
      onClick={(e) => e.stopPropagation()}
    />
  );
}

export function TabsCount(props: { value: number }) {
  return <Badge variant="secondary">{props.value}</Badge>;
}

export function HarnessListItem(props: {
  id: string;
  label: string;
  selected: boolean;
  enabled: boolean;
  onSelect: () => void;
  onToggle: (on: boolean) => void;
}) {
  return (
    <div
      class={cn(
        "flex items-center gap-1 rounded-md pr-1.5 transition-colors",
        props.selected ? "bg-accent" : "hover:bg-accent/50",
      )}
    >
      <button
        type="button"
        onClick={props.onSelect}
        aria-current={props.selected ? "true" : undefined}
        class="flex min-w-0 flex-1 flex-col rounded-md px-2 py-1 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <span class="truncate text-[12px]">{props.label}</span>
        <span class="truncate font-mono text-[10px] text-muted-foreground">{props.id}</span>
      </button>
      <Toggle
        checked={props.enabled}
        onChange={props.onToggle}
        label={`Enable ${props.label}`}
      />
    </div>
  );
}

/** What a harness has in its skills directory on this host. */
export function HostEntries(props: { entries: HarnessEntry[] }) {
  return (
    <Show
      when={props.entries.length > 0}
      fallback={<div class="text-[11px] text-muted-foreground">Directory is empty.</div>}
    >
      <div class="space-y-1">
        <For each={props.entries}>
          {(entry) => (
            <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px]">
              <span class="w-40 truncate font-mono">{entry.name}</span>
              <ToneBadge tone={entryMeta[entry.state].tone}>{entryMeta[entry.state].label}</ToneBadge>
              <span class="min-w-0 flex-1 truncate text-muted-foreground">{entry.kind}</span>
            </div>
          )}
        </For>
      </div>
    </Show>
  );
}

/** Provider settings already present in a harness's config file on disk. */
export function HostProviders(props: {
  providers: ExistingProvider[];
  fallback: string;
  idClass?: string;
}) {
  return (
    <Show
      when={props.providers.length > 0}
      fallback={<div class="text-[11px] text-muted-foreground">{props.fallback}</div>}
    >
      <div class="space-y-1">
        <For each={props.providers}>
          {(provider) => (
            <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px]">
              <span class={cn("truncate font-mono", props.idClass ?? "w-40")}>
                {provider.id}
                {provider.isDefault ? " (default)" : ""}
              </span>
              <ToneBadge tone={entryMeta[provider.state].tone}>
                {entryMeta[provider.state].label}
              </ToneBadge>
              <span class="min-w-0 flex-1 truncate font-mono text-muted-foreground">
                {[provider.baseUrl, provider.models.join(", ")].filter(Boolean).join(" · ")}
              </span>
            </div>
          )}
        </For>
      </div>
    </Show>
  );
}
