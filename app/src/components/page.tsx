import type { ReactNode } from "react";
import { AlertTriangle, Loader2, MoreHorizontal } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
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

export interface HeaderMenuItem {
  label: string;
  icon?: ReactNode;
  disabled?: boolean;
  onSelect: () => void;
}

/** The top bar of a page. Doubles as the Tauri window drag region. */
export function PageHeader({
  title,
  subtitle,
  overflow,
  children,
}: {
  title: string;
  subtitle?: string;
  /** Secondary actions shown in an overflow menu on narrow screens. */
  overflow?: HeaderMenuItem[];
  children?: ReactNode;
}) {
  return (
    <header
      data-tauri-drag-region
      className="flex min-h-12 shrink-0 select-none items-center justify-between gap-2 border-b bg-background px-4 py-2"
    >
      <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-2">
        <SidebarTrigger className="-ml-1 md:hidden" />
        <Separator orientation="vertical" className="mr-1 h-4 md:hidden" />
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
      {(children || (overflow && overflow.length > 0)) && (
        <div className="flex shrink-0 items-center gap-2">
          {children}
          {overflow && overflow.length > 0 && (
            <DropdownMenu>
              <DropdownMenuTrigger
                render={
                  <Button
                    size="icon-sm"
                    variant="outline"
                    className="sm:hidden"
                    aria-label="More actions"
                  />
                }
              >
                <MoreHorizontal />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="w-44">
                {overflow.map((item) => (
                  <DropdownMenuItem
                    key={item.label}
                    disabled={item.disabled}
                    onClick={item.onSelect}
                  >
                    {item.icon}
                    <span>{item.label}</span>
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          )}
        </div>
      )}
    </header>
  );
}

/** Compact single-row summary strip styled with official shadcn tokens. */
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
        "grid grid-cols-2 divide-x divide-y overflow-hidden rounded-lg bg-card ring-1 ring-foreground/10 sm:grid-cols-4 sm:divide-y-0",
        className,
      )}
    >
      {items.map((item) => {
        const inner = (
          <>
            <div className="truncate text-xs font-medium text-muted-foreground">
              {item.label}
            </div>
            <div
              className={cn(
                "mt-0.5 truncate text-xl font-semibold tracking-tight tabular-nums",
                item.tone,
              )}
            >
              {item.value}
            </div>
            {item.hint && (
              <div className="mt-0.5 truncate text-xs text-muted-foreground">{item.hint}</div>
            )}
          </>
        );
        if (item.onClick) {
          return (
            <button
              key={item.label}
              type="button"
              onClick={item.onClick}
              className="flex min-w-0 flex-col p-3.5 text-left transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
            >
              {inner}
            </button>
          );
        }
        return (
          <div key={item.label} className="flex min-w-0 flex-col p-3.5">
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
    <Empty className="h-full border-0">
      <EmptyHeader>
        <EmptyMedia variant="icon">{icon}</EmptyMedia>
        <EmptyTitle>{title}</EmptyTitle>
        {children && <EmptyDescription>{children}</EmptyDescription>}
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
        "flex h-full min-h-0 w-full flex-1 flex-col items-center justify-center gap-2 p-8 text-sm text-muted-foreground",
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
