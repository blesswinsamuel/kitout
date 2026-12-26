import type { ReactNode } from "react";
import { AlertTriangle, Loader2 } from "lucide-react";
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import { Separator } from "@/components/ui/separator";
import { SidebarTrigger } from "@/components/ui/sidebar";
import { cn } from "@/lib/utils";

/** The top bar of a page. Doubles as the Tauri window drag region. */
export function PageHeader({
  title,
  subtitle,
  children,
}: {
  title: string;
  subtitle?: string;
  children?: ReactNode;
}) {
  return (
    <header
      data-tauri-drag-region
      className="flex min-h-12 shrink-0 select-none flex-wrap items-center justify-between gap-x-3 gap-y-2 border-b bg-background/95 px-3 py-2 backdrop-blur sm:px-4"
    >
      <div
        data-tauri-drag-region
        className="flex min-w-0 flex-1 items-center gap-2"
      >
        <SidebarTrigger className="-ml-1 size-8 md:hidden" />
        <Separator orientation="vertical" className="mr-0.5 h-4 md:hidden" />
        <h1 data-tauri-drag-region className="truncate text-sm font-semibold tracking-tight">
          {title}
        </h1>
        {subtitle && (
          <span
            data-tauri-drag-region
            className="hidden truncate font-mono text-xs text-muted-foreground sm:inline"
          >
            {subtitle}
          </span>
        )}
      </div>
      {children && (
        <div className="flex shrink-0 items-center gap-1.5">{children}</div>
      )}
    </header>
  );
}

/** Compact single-row workbench metric strip (replaces generic 4-card KPI grids). */
export function StatusStrip({
  items,
  className,
}: {
  items: {
    label: string;
    value: string | number;
    hint?: string;
    tone?: string;
    onClick?: () => void;
  }[];
  className?: string;
}) {
  return (
    <div
      className={cn(
        "grid grid-cols-2 divide-x divide-y overflow-hidden rounded-lg border bg-card sm:grid-cols-4 sm:divide-y-0",
        className,
      )}
    >
      {items.map((item) => {
        const inner = (
          <>
            <div className="truncate text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
              {item.label}
            </div>
            <div className={cn("mt-0.5 truncate text-lg font-semibold tabular-nums", item.tone)}>
              {item.value}
            </div>
            {item.hint && (
              <div className="truncate text-[11px] text-muted-foreground">{item.hint}</div>
            )}
          </>
        );
        if (item.onClick) {
          return (
            <button
              key={item.label}
              type="button"
              onClick={item.onClick}
              className="flex min-w-0 flex-col px-3.5 py-2.5 text-left transition-colors hover:bg-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
            >
              {inner}
            </button>
          );
        }
        return (
          <div key={item.label} className="flex min-w-0 flex-col px-3.5 py-2.5">
            {inner}
          </div>
        );
      })}
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  children,
}: {
  icon: ReactNode;
  title: string;
  children?: ReactNode;
}) {
  return (
    <Empty className="h-full border-0 p-8">
      <EmptyHeader className="gap-2">
        <EmptyMedia variant="icon">{icon}</EmptyMedia>
        <EmptyTitle className="text-sm">{title}</EmptyTitle>
        {children && <EmptyDescription className="text-xs">{children}</EmptyDescription>}
      </EmptyHeader>
    </Empty>
  );
}

export function LoadingState({
  label = "Loading…",
  className,
}: {
  label?: string;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex h-full min-h-0 w-full flex-1 flex-col items-center justify-center gap-2 p-8 text-xs text-muted-foreground",
        className,
      )}
    >
      <Loader2 className="size-4 animate-spin text-primary" />
      <span>{label}</span>
    </div>
  );
}

export function ErrorState({
  icon,
  title,
  message,
  action,
}: {
  icon?: ReactNode;
  title: string;
  message?: string;
  action?: ReactNode;
}) {
  return (
    <EmptyState icon={icon ?? <AlertTriangle />} title={title}>
      <div className="space-y-3">
        {message && <p className="font-mono break-words">{message}</p>}
        {action}
      </div>
    </EmptyState>
  );
}
