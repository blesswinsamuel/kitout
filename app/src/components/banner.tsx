import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export type BannerTone = "success" | "destructive" | "conflict" | "warning" | "neutral";

const toneClasses: Record<BannerTone, string> = {
  success: "bg-success/80 text-success-foreground border-success-foreground/15",
  destructive: "bg-destructive/10 text-destructive border-destructive/20",
  conflict: "bg-conflict-bg text-conflict border-conflict/20",
  warning: "bg-warning text-warning-foreground border-warning-foreground/20",
  neutral: "bg-muted/60 text-foreground border-border",
};

export function Banner({
  tone,
  icon,
  actions,
  children,
  className,
}: {
  tone: BannerTone;
  icon?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex shrink-0 flex-wrap items-center gap-x-2.5 gap-y-1.5 border-b px-4 py-2 text-xs",
        toneClasses[tone],
        className,
      )}
    >
      {icon && <span className="shrink-0 [&_svg]:size-3.5">{icon}</span>}
      <div className="min-w-0 flex-1 break-words">{children}</div>
      {actions && <div className="flex shrink-0 items-center gap-1">{actions}</div>}
    </div>
  );
}
