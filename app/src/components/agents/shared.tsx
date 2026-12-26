import type { ReactNode } from "react";
import { ToneBadge } from "@/components/tone-badge";
import { Badge } from "@/components/ui/badge";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { entryMeta } from "@/lib/agents";
import type { ExistingProvider, HarnessEntry } from "@/lib/api";
import { cn } from "@/lib/utils";

export function Field({
  label,
  hint,
  children,
  className,
}: {
  label: string;
  hint?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("space-y-1.5", className)}>
      <Label className="text-xs font-medium text-muted-foreground">{label}</Label>
      {children}
      {hint && <p className="text-[11px] text-muted-foreground">{hint}</p>}
    </div>
  );
}

export function Toggle({
  checked,
  onChange,
  label,
  disabled,
}: {
  checked: boolean;
  onChange: (on: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <Switch
      checked={checked}
      onCheckedChange={onChange}
      disabled={disabled}
      aria-label={label}
      onClick={(e) => e.stopPropagation()}
    />
  );
}

export function TabsCount({ value }: { value: number }) {
  return (
    <Badge variant="secondary" className="h-4.5 px-1.5 text-[10px]">
      {value}
    </Badge>
  );
}

export function HarnessListItem({
  id,
  label,
  selected,
  enabled,
  onSelect,
  onToggle,
}: {
  id: string;
  label: string;
  selected: boolean;
  enabled: boolean;
  onSelect: () => void;
  onToggle: (on: boolean) => void;
}) {
  return (
    <div
      className={cn(
        "flex items-center gap-1 rounded-md pr-1.5 transition-colors",
        selected ? "bg-accent" : "hover:bg-accent/50",
      )}
    >
      <button
        type="button"
        onClick={onSelect}
        aria-current={selected ? "true" : undefined}
        className="flex min-w-0 flex-1 flex-col rounded-md px-2 py-1.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <span className="truncate text-xs font-medium">{label}</span>
        <span className="truncate font-mono text-[11px] text-muted-foreground">{id}</span>
      </button>
      <Toggle checked={enabled} onChange={onToggle} label={`Enable ${label}`} />
    </div>
  );
}

/** What a harness has in its skills directory on this host. */
export function HostEntries({ entries }: { entries: HarnessEntry[] }) {
  if (entries.length === 0) {
    return <div className="text-xs text-muted-foreground">Directory is empty.</div>;
  }
  return (
    <div className="space-y-1">
      {entries.map((entry) => (
        <div key={entry.name} className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs">
          <span className="w-40 truncate font-mono">{entry.name}</span>
          <ToneBadge tone={entryMeta[entry.state].tone}>
            {entryMeta[entry.state].label}
          </ToneBadge>
          <span className="min-w-0 flex-1 truncate text-muted-foreground">{entry.kind}</span>
        </div>
      ))}
    </div>
  );
}

/** Provider settings already present in a harness's config file on disk. */
export function HostProviders({
  providers,
  fallback,
  idClass,
}: {
  providers: ExistingProvider[];
  fallback: string;
  idClass?: string;
}) {
  if (providers.length === 0) {
    return <div className="text-xs text-muted-foreground">{fallback}</div>;
  }
  return (
    <div className="space-y-1">
      {providers.map((provider) => (
        <div
          key={provider.id}
          className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs"
        >
          <span className={cn("truncate font-mono", idClass ?? "w-40")}>
            {provider.id}
            {provider.isDefault ? " (default)" : ""}
          </span>
          <ToneBadge tone={entryMeta[provider.state].tone}>
            {entryMeta[provider.state].label}
          </ToneBadge>
          <span className="min-w-0 flex-1 truncate font-mono text-muted-foreground">
            {[provider.baseUrl, provider.models.join(", ")].filter(Boolean).join(" · ")}
          </span>
        </div>
      ))}
    </div>
  );
}
