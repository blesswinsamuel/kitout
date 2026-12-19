import { splitProps, type JSX } from "solid-js";
import { cn } from "../../lib/cn";

export function Card(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const [local, rest] = splitProps(props, ["class"]);
  return <div class={cn("rounded-lg border bg-background shadow-xs", local.class)} {...rest} />;
}

export function CardHeader(props: { title: string; description?: string; children?: JSX.Element }) {
  return (
    <div class="flex flex-wrap items-start justify-between gap-4 border-b px-4 py-3">
      <div class="min-w-0">
        <div class="text-[13px] font-semibold">{props.title}</div>
        {props.description && <div class="text-xs text-muted-foreground">{props.description}</div>}
      </div>
      {props.children}
    </div>
  );
}
