import {
  Bot,
  GitCompareArrows,
  LayoutDashboard,
  MoreHorizontal,
} from "lucide-react";
import { useSidebar } from "@/components/ui/sidebar";
import type { View } from "@/lib/routes";
import { cn } from "@/lib/utils";

const items: { id: View; label: string; icon: typeof LayoutDashboard }[] = [
  { id: "overview", label: "Overview", icon: LayoutDashboard },
  { id: "changes", label: "Changes", icon: GitCompareArrows },
  { id: "agents", label: "Agents", icon: Bot },
];

export function MobileNav({
  view,
  onSelect,
  pending,
  conflicts,
}: {
  view: View;
  onSelect: (v: View) => void;
  pending: number;
  conflicts: number;
}) {
  const { setOpenMobile } = useSidebar();

  return (
    <nav
      aria-label="Mobile navigation"
      className="flex shrink-0 select-none items-center justify-around border-t bg-background/95 px-2 pt-1 pb-[max(0.375rem,env(safe-area-inset-bottom))] backdrop-blur md:hidden"
    >
      {items.map((entry) => {
        const Icon = entry.icon;
        const active = view === entry.id;
        return (
          <button
            key={entry.id}
            type="button"
            onClick={() => onSelect(entry.id)}
            aria-current={active ? "page" : undefined}
            className={cn(
              "relative flex min-w-16 flex-col items-center gap-0.5 rounded-md px-2 py-1 text-[11px] font-medium transition-colors",
              active ? "text-primary" : "text-muted-foreground hover:text-foreground",
            )}
          >
            <Icon className="size-4" />
            <span>{entry.label}</span>
            {entry.id === "changes" && pending > 0 && (
              <span
                className={cn(
                  "absolute top-0.5 right-3 flex h-4 min-w-4 items-center justify-center rounded-full px-1 text-[10px] font-semibold tabular-nums",
                  conflicts > 0
                    ? "bg-conflict text-white"
                    : "bg-primary text-primary-foreground",
                )}
              >
                {pending}
              </span>
            )}
          </button>
        );
      })}
      <button
        type="button"
        onClick={() => setOpenMobile(true)}
        className="flex min-w-16 flex-col items-center gap-0.5 rounded-md px-2 py-1 text-[11px] font-medium text-muted-foreground transition-colors hover:text-foreground"
      >
        <MoreHorizontal className="size-4" />
        <span>More</span>
      </button>
    </nav>
  );
}
