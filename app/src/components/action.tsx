import { Ban, Check, CircleAlert, Minus, PencilLine, Plus } from "lucide-solid";
import type { JSX } from "solid-js";
import type { Action } from "../lib/api";
import { Badge } from "./ui/badge";

type Tone = "neutral" | "success" | "warning" | "danger" | "conflict";

const badgeVariants: Record<Tone, "secondary" | "success-light" | "warning-light" | "destructive-light" | "outline"> = {
  neutral: "secondary",
  success: "success-light",
  warning: "warning-light",
  danger: "destructive-light",
  conflict: "outline",
};

export const actionMeta: Record<
  Action,
  { label: string; tone: Tone; icon: () => JSX.Element }
> = {
  conflict: { label: "Conflict", tone: "conflict", icon: () => <CircleAlert /> },
  create: { label: "Create", tone: "success", icon: () => <Plus /> },
  update: { label: "Update", tone: "warning", icon: () => <PencilLine /> },
  remove: { label: "Remove", tone: "danger", icon: () => <Minus /> },
  blocked: { label: "Blocked", tone: "neutral", icon: () => <Ban /> },
  ok: { label: "Up to date", tone: "neutral", icon: () => <Check /> },
};

export function ActionBadge(props: { action: Action }) {
  const meta = () => actionMeta[props.action];
  return (
    <Badge
      variant={badgeVariants[meta().tone]}
      class={meta().tone === "conflict" ? "border-conflict/20 bg-conflict/10 text-conflict" : undefined}
    >
      {meta().label}
    </Badge>
  );
}

export function ActionIcon(props: { action: Action }) {
  const tone = () => actionMeta[props.action].tone;
  return (
    <span
      class="flex size-5 shrink-0 items-center justify-center rounded [&_svg]:size-3"
      classList={{
        "bg-conflict/10 text-conflict": tone() === "conflict",
        "bg-success text-success-foreground": tone() === "success",
        "bg-warning text-warning-foreground": tone() === "warning",
        "bg-destructive/10 text-destructive": tone() === "danger",
        "bg-muted text-muted-foreground": tone() === "neutral",
      }}
    >
      {actionMeta[props.action].icon()}
    </span>
  );
}
