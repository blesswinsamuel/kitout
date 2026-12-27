import { useState } from "react";
import { FileDiff, Plus, RefreshCcw, TriangleAlert } from "lucide-react";
import { HarnessesTab } from "@/components/agents/harnesses-tab";
import { McpTab } from "@/components/agents/mcp-tab";
import { OverviewTab } from "@/components/agents/overview-tab";
import { ProvidersTab } from "@/components/agents/providers-tab";
import { Field, TabsCount } from "@/components/agents/shared";
import { SkillsTab } from "@/components/agents/skills-tab";
import { AgentsProvider, useCreateAgentsController } from "@/components/agents/state";
import { Banner } from "@/components/banner";
import { DiffView } from "@/components/diff-view";
import { OptionSelect } from "@/components/option-select";
import { ErrorState, LoadingState, PageHeader } from "@/components/page";
import { ToneBadge } from "@/components/tone-badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { hasAgents, tabIds, type TabId } from "@/lib/agents";
import { api, errorMessage } from "@/lib/api";

export function AgentsView({ onSaved }: { onSaved: () => Promise<void> | void }) {
  const controller = useCreateAgentsController(onSaved);
  const {
    info,
    infoError,
    infoLoading,
    isInitialLoading,
    profile,
    selectProfile,
    profiles,
    activeProfile,
    cleanedDraft,
    dirty,
    discardDraft,
    saving,
    error,
    setError,
    refresh,
    save,
    conflicts,
    tab,
    setTab,
    enabledCount,
    providerIds,
    mcpIds,
    allSkills,
    addHarnessOpen,
    setAddHarnessOpen,
    newHarness,
    setNewHarness,
    newDir,
    setNewDir,
    addHarness,
    closeAddHarness,
    canAddHarness,
    allHarnessIds,
  } = controller;

  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffText, setDiffText] = useState<string | null>(null);
  const [diffError, setDiffError] = useState<string | null>(null);

  const openDiff = async () => {
    if (!activeProfile) return;
    setDiffOpen(true);
    setDiffLoading(true);
    setDiffError(null);
    setDiffText(null);
    try {
      setDiffText(await api.diffAgents(activeProfile.profile, cleanedDraft));
    } catch (e) {
      setDiffError(errorMessage(e));
    } finally {
      setDiffLoading(false);
    }
  };

  return (
    <AgentsProvider value={controller}>
      <div className="flex h-full flex-col">
        <PageHeader title="AI agents" subtitle={info ? `host · ${info.host}` : undefined}>
          {profiles.length > 1 && (
            <div className="flex items-center gap-1.5">
              <span className="text-xs text-muted-foreground max-sm:hidden">Profile</span>
              <OptionSelect
                size="sm"
                value={profile}
                onChange={selectProfile}
                ariaLabel="Profile"
                options={profiles.map((p) => ({
                  value: p.profile,
                  label: `${p.profile}${hasAgents(p.agents) ? " · configured" : ""}`,
                }))}
              />
            </div>
          )}
          {dirty && (
            <ToneBadge tone="warning" className="max-sm:hidden">
              Unsaved
            </ToneBadge>
          )}
          <Button
            size="sm"
            variant="outline"
            onClick={() => void refresh()}
            disabled={infoLoading}
            title="Refresh"
          >
            <RefreshCcw className={infoLoading ? "size-3.5 animate-spin" : "size-3.5"} />
            <span className="max-sm:hidden">Refresh</span>
          </Button>
          <Button
            size="sm"
            onClick={() => void save()}
            disabled={saving || !activeProfile || !dirty}
          >
            {saving ? "Saving…" : "Save"}
          </Button>
        </PageHeader>

        {error && (
          <Banner
            tone="destructive"
            actions={
              <Button variant="ghost" size="sm" onClick={() => setError(null)}>
                Dismiss
              </Button>
            }
          >
            {error}
          </Banner>
        )}
        {info?.blocked && (
          <Banner tone="destructive" icon={<TriangleAlert />}>
            {info.blocked}
          </Banner>
        )}
        {conflicts.length > 0 && (
          <Banner tone="conflict" icon={<TriangleAlert />}>
            Already on disk, not managed by kitout: {conflicts.join(", ")}. Applying will ask you to
            overwrite, adopt or skip each one in Changes; nothing is replaced automatically.
          </Banner>
        )}
        {info && infoError && (
          <Banner tone="destructive">
            <span className="font-mono">{infoError}</span>
          </Banner>
        )}

        {isInitialLoading ? (
          <LoadingState label="Reading agent config…" />
        ) : !info && infoError ? (
          <ErrorState
            title="Could not read AI agents"
            message={infoError}
            action={
              <Button variant="outline" onClick={() => void refresh()}>
                Try again
              </Button>
            }
          />
        ) : info && !activeProfile ? (
          <div className="p-4 text-xs text-muted-foreground">This host has no profiles.</div>
        ) : info ? (
          <>
            <div className="shrink-0 overflow-x-auto border-b px-4 py-2">
              <Tabs
                value={tab}
                onValueChange={(id) => {
                  if (tabIds.includes(id as TabId)) setTab(id as TabId);
                }}
              >
                <TabsList>
                  <TabsTrigger value="overview">Overview</TabsTrigger>
                  <TabsTrigger value="harnesses">
                    Harnesses
                    <TabsCount value={enabledCount} />
                    {conflicts.length > 0 && (
                      <span className="size-1.5 rounded-full bg-destructive" title="Has conflicts" />
                    )}
                  </TabsTrigger>
                  <TabsTrigger value="mcp">
                    MCP
                    <TabsCount value={mcpIds.length} />
                  </TabsTrigger>
                  <TabsTrigger value="providers">
                    Providers
                    <TabsCount value={providerIds.length} />
                  </TabsTrigger>
                  <TabsTrigger value="skills">
                    Skills
                    <TabsCount value={allSkills.length} />
                  </TabsTrigger>
                </TabsList>
              </Tabs>
            </div>

            <div className="min-h-0 flex-1 overflow-hidden">
              {tab === "overview" && <OverviewTab />}
              {tab === "harnesses" && <HarnessesTab />}
              {tab === "mcp" && <McpTab />}
              {tab === "providers" && <ProvidersTab />}
              {tab === "skills" && <SkillsTab />}
            </div>

            {dirty && (
              <div className="flex shrink-0 items-center justify-between gap-3 border-t bg-card px-4 py-2.5 pb-[max(0.625rem,env(safe-area-inset-bottom))] text-xs">
                <span className="text-muted-foreground">
                  Unsaved changes in profile{" "}
                  <span className="font-mono font-medium text-foreground">
                    {activeProfile?.profile}
                  </span>
                </span>
                <div className="flex items-center gap-2">
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => void openDiff()}
                    disabled={saving}
                  >
                    <FileDiff /> Review diff
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={discardDraft}
                    disabled={saving}
                  >
                    Discard
                  </Button>
                  <Button size="sm" onClick={() => void save()} disabled={saving}>
                    {saving ? "Saving…" : "Save to kitout.yaml"}
                  </Button>
                </div>
              </div>
            )}
          </>
        ) : null}

        <Dialog
          open={addHarnessOpen}
          onOpenChange={(open) => {
            if (!open) closeAddHarness();
            else setAddHarnessOpen(true);
          }}
        >
          <DialogContent className="sm:max-w-md">
            <DialogHeader>
              <DialogTitle>Add custom harness</DialogTitle>
            </DialogHeader>
            <div className="space-y-3">
              <Field label="Harness id" hint="Short identifier written to kitout.yaml.">
                <Input
                  value={newHarness}
                  onChange={(e) => setNewHarness(e.target.value)}
                  placeholder="another-harness"
                  aria-label="New harness name"
                  className="font-mono text-xs"
                />
              </Field>
              <Field
                label="Skills directory"
                hint="Required for custom harnesses: a ~/… or absolute path."
              >
                <Input
                  value={newDir}
                  onChange={(e) => setNewDir(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && canAddHarness) {
                      addHarness();
                      setAddHarnessOpen(false);
                    }
                  }}
                  placeholder="~/.another-agent/skills"
                  aria-label="New harness skills directory"
                  className="font-mono text-xs"
                />
              </Field>
              {newHarness.trim() && allHarnessIds.includes(newHarness.trim()) && (
                <div className="text-xs text-destructive">
                  A harness with this id already exists.
                </div>
              )}
            </div>
            <DialogFooter>
              <Button size="sm" variant="outline" onClick={closeAddHarness}>
                Cancel
              </Button>
              <Button
                size="sm"
                onClick={() => {
                  addHarness();
                  setAddHarnessOpen(false);
                }}
                disabled={!canAddHarness}
              >
                <Plus className="size-3.5" /> Add harness
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>

        <Dialog open={diffOpen} onOpenChange={setDiffOpen}>
          <DialogContent className="sm:max-w-2xl">
            <DialogHeader>
              <DialogTitle>Review kitout.yaml changes</DialogTitle>
              <DialogDescription>
                Exact diff for profile{" "}
                <span className="font-mono">{activeProfile?.profile}</span> before saving.
              </DialogDescription>
            </DialogHeader>
            <div className="max-h-[60vh] overflow-y-auto">
              {diffLoading ? (
                <div className="py-6 text-center text-xs text-muted-foreground">
                  Computing YAML diff…
                </div>
              ) : diffError ? (
                <div className="rounded-md border border-destructive/25 bg-destructive/10 p-3 text-xs text-destructive">
                  {diffError}
                </div>
              ) : diffText ? (
                <DiffView diff={diffText} />
              ) : (
                <div className="py-6 text-center text-xs text-muted-foreground">
                  No changes to kitout.yaml.
                </div>
              )}
            </div>
            <DialogFooter>
              <Button size="sm" variant="outline" onClick={() => setDiffOpen(false)}>
                Close
              </Button>
              <Button
                size="sm"
                disabled={saving || diffLoading || Boolean(diffError) || !diffText}
                onClick={() => {
                  setDiffOpen(false);
                  void save();
                }}
              >
                {saving ? "Saving…" : "Save to kitout.yaml"}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </div>
    </AgentsProvider>
  );
}
