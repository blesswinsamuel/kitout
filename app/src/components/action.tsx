import { Ban, Check, CircleAlert, Minus, PencilLine, Plus } from "lucide-solid";
import type { JSX } from "solid-js";
import type { Action } from "../lib/api";
import { Badge } from "./ui/badge";

export const actionMeta: Record<
  Action,
  { label: string; tone: "neutral" | "success" | "warning" | "danger" | "conflict"; icon: () => JSX.Element }
> = {
  conflict: { label: "Conflict", tone: "conflict", icon: () => <CircleAlert /> },
  create: { label: "Create", tone: "success", icon: () => <Plus /> },
  update: { label: "Update", tone: "warning", icon: () => <PencilLine /> },
  remove: { label: "Remove", tone: "danger", icon: () => <Minus /> },
  blocked: { label: "Blocked", tone: "neutral", icon: () => <Ban /> },
  ok: { label: "Up to date", tone: "neutral", icon: () => <Check /> },
};

export function ActionBadge(props: { action: Action }) {
  return <Badge tone={actionMeta[props.action].tone}>{actionMeta[props.action].label}</Badge>;
}

export function ActionIcon(props: { action: Action }) {
  const tone = () => actionMeta[props.action].tone;
  return (
    <span
      class="flex size-5 shrink-0 items-center justify-center rounded [&_svg]:size-3"
      classList={{
        "bg-conflict/15 text-conflict": tone() === "conflict",
        "bg-success/15 text-success": tone() === "success",
        "bg-warning/15 text-warning": tone() === "warning",
        "bg-danger/15 text-danger": tone() === "danger",
        "bg-muted text-muted-foreground": tone() === "neutral",
      }}
    >
      {actionMeta[props.action].icon()}
    </span>
  );
}
