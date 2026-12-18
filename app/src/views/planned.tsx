import { Bot, KeyRound, Package, RefreshCcw, Server } from "lucide-solid";
import type { JSX } from "solid-js";
import { EmptyState, PageHeader } from "../components/page";
import { Badge } from "../components/ui/badge";

const planned: Record<string, { title: string; icon: () => JSX.Element; body: string }> = {
  packages: {
    title: "Packages",
    icon: () => <Package />,
    body: "Install and pin CLI tools and runtimes with mise, from the same profiles as your dotfiles.",
  },
  agents: {
    title: "AI agents",
    icon: () => <Bot />,
    body: "Configure Claude Code, Codex, OpenCode and Pi from one place: providers and models from models.dev, MCP servers, rules, skills and commands.",
  },
  secrets: {
    title: "Secrets",
    icon: () => <KeyRound />,
    body: "See every secret reference, whether it resolves, and store values in the OS keychain. Templates can already use secret('op://…'), keychain://, env://, dotenv:// and age://.",
  },
  updates: {
    title: "Updates",
    icon: () => <RefreshCcw />,
    body: "Everything that is behind upstream (mise tools, harness versions, models.dev, Homebrew, flake inputs), updated as one commit.",
  },
  machines: {
    title: "Machines",
    icon: () => <Server />,
    body: "Manage other machines over SSH: see their drift and apply from here.",
  },
};

export function PlannedView(props: { id: keyof typeof planned }) {
  const p = () => planned[props.id];
  return (
    <div class="flex h-full flex-col">
      <PageHeader title={p().title} />
      <EmptyState icon={p().icon()} title={p().title}>
        <div class="space-y-3">
          <Badge tone="primary">Planned</Badge>
          <p>{p().body}</p>
        </div>
      </EmptyState>
    </div>
  );
}
