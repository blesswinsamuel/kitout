import { Ban, Check, CircleAlert, Minus, PencilLine, Plus } from "lucide-react";
import type { ReactNode } from "react";
import type { Action } from "@/lib/api";
import { cn } from "@/lib/utils";
import { ToneBadge, type Tone } from "./tone-badge";

export const actionMeta: Record<
  Action,
  { label: string; tone: Tone; icon: () => ReactNode }
> = {
  conflict: { label: "Conflict", tone: "conflict", icon: () => <CircleAlert /> },
  create: { label: "Create", tone: "success", icon: () => <Plus /> },
  update: { label: "Update", tone: "warning", icon: () => <PencilLine /> },
  remove: { label: "Remove", tone: "danger", icon: () => <Minus /> },
  blocked: { label: "Blocked", tone: "neutral", icon: () => <Ban /> },
  ok: { label: "Up to date", tone: "neutral", icon: () => <Check /> },
};

export function ActionBadge({ action }: { action: Action }) {
  const meta = actionMeta[action];
  return <ToneBadge tone={meta.tone}>{meta.label}</ToneBadge>;
}

const iconToneClasses: Record<Tone, string> = {
  conflict: "bg-conflict-bg text-conflict",
  success: "bg-success text-success-foreground",
  warning: "bg-warning text-warning-foreground",
  danger: "bg-destructive/10 text-destructive",
  primary: "bg-primary/10 text-primary",
  neutral: "bg-muted text-muted-foreground",
};

export function ActionIcon({ action }: { action: Action }) {
  const meta = actionMeta[action];
  return (
    <span
      className={cn(
        "flex size-5 shrink-0 items-center justify-center rounded [&_svg]:size-3",
        iconToneClasses[meta.tone],
      )}
    >
      {meta.icon()}
    </span>
  );
}
