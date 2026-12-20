import { Show, type JSX } from "solid-js";
import { cn } from "../lib/utils";

export type BannerTone = "success" | "warning" | "destructive" | "info" | "conflict";

const tones: Record<BannerTone, string> = {
  success: "bg-success text-success-foreground",
  warning: "bg-warning text-warning-foreground",
  destructive: "bg-destructive/10 text-destructive",
  info: "bg-info text-info-foreground",
  conflict: "bg-conflict/10 text-conflict",
};

/** A full-width strip under the page header: errors, notices and apply results. */
export function Banner(props: {
  tone?: BannerTone;
  icon?: JSX.Element;
  children: JSX.Element;
  actions?: JSX.Element;
  class?: string;
}) {
  return (
    <div
      class={cn(
        "flex flex-wrap items-center justify-between gap-x-4 gap-y-1.5 border-b px-4 py-2 text-xs",
        tones[props.tone ?? "info"],
        props.class,
      )}
    >
      <div class="flex min-w-0 flex-1 items-start gap-2">
        <Show when={props.icon}>
          <span class="mt-0.5 shrink-0 [&_svg]:size-3.5">{props.icon}</span>
        </Show>
        <span class="selectable min-w-0 flex-1 break-words">{props.children}</span>
      </div>
      <Show when={props.actions}>
        <div class="flex shrink-0 items-center gap-1 [&_button]:text-current [&_button:hover]:bg-current/10">
          {props.actions}
        </div>
      </Show>
    </div>
  );
}
