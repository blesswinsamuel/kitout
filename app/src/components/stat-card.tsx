import type { JSX } from "solid-js";
import { cn } from "../lib/utils";

/** A compact metric tile. Becomes a button when `onClick` is given. */
export function StatCard(props: {
  label: string;
  value: string | number;
  hint?: string;
  tone?: string;
  icon?: JSX.Element;
  onClick?: () => void;
  class?: string;
}) {
  const content = (
    <>
      <div class="flex items-center justify-between gap-2 text-xs text-muted-foreground">
        <span class="truncate">{props.label}</span>
        <span class="text-muted-foreground/70 [&_svg]:size-3.5">{props.icon}</span>
      </div>
      <div class={cn("text-2xl font-semibold tabular-nums", props.tone)}>{props.value}</div>
      {props.hint && (
        <div class="truncate text-[11px] text-muted-foreground">{props.hint}</div>
      )}
    </>
  );
  const classes = cn(
    "flex min-w-0 flex-col gap-0.5 rounded-lg bg-card px-4 py-3 text-left text-card-foreground ring-1 ring-foreground/10 transition-colors",
    props.onClick &&
      "cursor-pointer outline-none hover:bg-accent/40 focus-visible:ring-2 focus-visible:ring-ring active:bg-accent/60",
    props.class,
  );
  if (props.onClick) {
    return (
      <button type="button" onClick={props.onClick} class={classes}>
        {content}
      </button>
    );
  }
  return <div class={classes}>{content}</div>;
}
