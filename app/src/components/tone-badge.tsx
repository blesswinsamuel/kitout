import type { ReactNode } from "react";
import { Badge } from "@/components/ui/badge";
import { cn } from "@/lib/utils";

export type Tone = "neutral" | "success" | "warning" | "danger" | "primary" | "conflict";

const toneClasses: Record<Tone, string> = {
  neutral: "border-transparent bg-secondary text-secondary-foreground",
  success: "border-success-foreground/20 bg-success text-success-foreground",
  warning: "border-warning-foreground/20 bg-warning text-warning-foreground",
  danger: "border-destructive/25 bg-destructive/10 text-destructive",
  primary: "border-primary/25 bg-primary/10 text-primary",
  conflict: "border-conflict/25 bg-conflict-bg text-conflict",
};

export function ToneBadge({
  tone,
  children,
  title,
  className,
}: {
  tone: Tone;
  children: ReactNode;
  title?: string;
  className?: string;
}) {
  return (
    <Badge
      variant="outline"
      title={title}
      className={cn("h-5 px-1.5 text-[11px] font-medium", toneClasses[tone], className)}
    >
      {children}
    </Badge>
  );
}
