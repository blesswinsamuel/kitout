import { splitProps, type JSX } from "solid-js";
import { cn } from "../../lib/cn";

type Tone = "neutral" | "success" | "warning" | "danger" | "conflict" | "primary";

const tones: Record<Tone, string> = {
  neutral: "bg-muted text-muted-foreground",
  success: "bg-success/15 text-success",
  warning: "bg-warning/15 text-warning",
  danger: "bg-danger/15 text-danger",
  conflict: "bg-conflict/15 text-conflict",
  primary: "bg-primary/15 text-primary",
};

export function Badge(props: JSX.HTMLAttributes<HTMLSpanElement> & { tone?: Tone }) {
  const [local, rest] = splitProps(props, ["tone", "class"]);
  return (
    <span
      class={cn(
        "inline-flex h-[18px] items-center rounded px-1.5 text-[11px] font-medium whitespace-nowrap tabular-nums",
        tones[local.tone ?? "neutral"],
        local.class,
      )}
      {...rest}
    />
  );
}
