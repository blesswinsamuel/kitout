import type { ReactNode } from "react";
import { Server } from "lucide-react";
import { EmptyState, PageHeader } from "@/components/page";
import { ToneBadge } from "@/components/tone-badge";

const planned: Record<string, { title: string; icon: () => ReactNode; body: string }> = {
  machines: {
    title: "Machines",
    icon: () => <Server />,
    body: "Manage other machines over SSH: see their drift and apply from here.",
  },
};

export function PlannedView({ id }: { id: keyof typeof planned }) {
  const p = planned[id];
  return (
    <div className="flex h-full flex-col">
      <PageHeader title={p.title} />
      <EmptyState icon={p.icon()} title={p.title}>
        <div className="space-y-3">
          <ToneBadge tone="primary">Planned</ToneBadge>
          <p>{p.body}</p>
        </div>
      </EmptyState>
    </div>
  );
}
