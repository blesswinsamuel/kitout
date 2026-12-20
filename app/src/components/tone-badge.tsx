import type { JSX } from "solid-js";
import { Badge } from "./ui/badge";
import { cn } from "../lib/utils";

export type Tone = "neutral" | "success" | "warning" | "danger" | "primary" | "conflict";

const toneVariants: Record<
  Tone,
  "secondary" | "success-light" | "warning-light" | "destructive-light" | "primary-light" | "outline"
> = {
  neutral: "secondary",
  success: "success-light",
  warning: "warning-light",
  danger: "destructive-light",
  primary: "primary-light",
  conflict: "outline",
};

export function ToneBadge(props: {
  tone: Tone;
  children: JSX.Element;
  title?: string;
  class?: string;
}) {
  return (
    <Badge
      variant={toneVariants[props.tone]}
      title={props.title}
      class={cn(
        props.tone === "conflict" && "border-conflict/20 bg-conflict/10 text-conflict",
        props.class,
      )}
    >
      {props.children}
    </Badge>
  );
}
