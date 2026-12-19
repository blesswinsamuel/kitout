import { splitProps, type JSX } from "solid-js";
import { cn } from "../../lib/cn";

type Variant = "default" | "secondary" | "outline" | "ghost" | "destructive";
type Size = "sm" | "md" | "icon";

const variants: Record<Variant, string> = {
  default: "bg-primary text-primary-foreground hover:brightness-110 shadow-sm",
  secondary: "bg-accent text-foreground hover:bg-accent/80",
  outline: "border bg-background hover:bg-accent shadow-xs",
  ghost: "hover:bg-accent",
  destructive: "bg-danger text-white hover:brightness-110 shadow-sm",
};

const sizes: Record<Size, string> = {
  sm: "h-6 px-2 text-xs gap-1 rounded-md max-sm:h-8 max-sm:px-3 max-sm:text-[13px]",
  md: "h-7 px-3 text-[13px] gap-1.5 rounded-md max-sm:h-9 max-sm:px-4",
  icon: "h-7 w-7 rounded-md max-sm:h-9 max-sm:w-9",
};

export interface ButtonProps extends JSX.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  size?: Size;
}

export function Button(props: ButtonProps) {
  const [local, rest] = splitProps(props, ["variant", "size", "class"]);
  return (
    <button
      type="button"
      class={cn(
        "inline-flex shrink-0 items-center justify-center font-medium whitespace-nowrap transition-colors outline-none focus-visible:ring-2 focus-visible:ring-primary/50 disabled:pointer-events-none disabled:opacity-50 [&_svg]:size-3.5",
        variants[local.variant ?? "default"],
        sizes[local.size ?? "md"],
        local.class,
      )}
      {...rest}
    />
  );
}
