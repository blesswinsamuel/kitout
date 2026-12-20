import { Plus, RefreshCcw, TriangleAlert } from "lucide-solid";
import { Match, Show, Switch } from "solid-js";
import { Banner } from "../components/banner";
import { Field, TabsCount } from "../components/agents/shared";
import { createAgentsController, AgentsProvider } from "../components/agents/state";
import { HarnessesTab } from "../components/agents/harnesses-tab";
import { McpTab } from "../components/agents/mcp-tab";
import { OverviewTab } from "../components/agents/overview-tab";
import { ProvidersTab } from "../components/agents/providers-tab";
import { SkillsTab } from "../components/agents/skills-tab";
import { ErrorState, LoadingState, PageHeader } from "../components/page";
import { OptionSelect } from "../components/option-select";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../components/ui/dialog";
import { Input } from "../components/ui/input";
import { Tabs, TabsList, TabsTrigger } from "../components/ui/tabs";
import { hasAgents, tabIds, type TabId } from "../lib/agents";

export function AgentsView(props: { onSaved: () => Promise<void> | void }) {
  const controller = createAgentsController(props.onSaved);
  const {
    state,
    info,
    infoError,
    infoLoading,
    profile,
    selectProfile,
    profiles,
    dirty,
    saving,
    error,
    setError,
    notice,
    setNotice,
    refresh,
    save,
    conflicts,
    tab,
    setTab,
    enabledCount,
    providerIds,
    mcpIds,
    allSkills,
    activeProfile,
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

  return (
    <AgentsProvider value={controller}>
      <div class="flex h-full flex-col">
        <PageHeader title="AI agents" subtitle={info() ? `host · ${info()!.host}` : undefined}>
          <Show when={profiles().length > 1}>
            <label class="flex items-center gap-1.5">
              <span class="text-xs text-muted-foreground max-sm:hidden">Profile</span>
              <OptionSelect
                size="sm"
                value={profile()}
                onChange={selectProfile}
                ariaLabel="Profile"
                options={profiles().map((p) => ({
                  value: p.profile,
                  label: `${p.profile}${hasAgents(p.agents) ? " · configured" : ""}`,
                }))}
              />
            </label>
          </Show>
          <Show when={dirty()}>
            <Badge variant="warning-light" class="max-sm:hidden">
              Unsaved
            </Badge>
          </Show>
          <Button size="sm" variant="outline" onClick={() => void refresh()} disabled={infoLoading()}>
            <RefreshCcw class={infoLoading() ? "animate-spin" : ""} />
            Refresh
          </Button>
          <Button
            size="sm"
            onClick={() => void save()}
            disabled={saving() || !activeProfile() || !dirty()}
          >
            {saving() ? "Saving…" : "Save"}
          </Button>
        </PageHeader>

        <Show when={error()}>
          {(message) => (
            <Banner
              tone="destructive"
              actions={
                <Button variant="ghost" size="sm" onClick={() => setError(null)}>
                  Dismiss
                </Button>
              }
            >
              {message()}
            </Banner>
          )}
        </Show>
        <Show when={notice()}>
          {(message) => (
            <Banner
              tone="success"
              actions={
                <Button variant="ghost" size="sm" onClick={() => setNotice(null)}>
                  Dismiss
                </Button>
              }
            >
              {message()}
            </Banner>
          )}
        </Show>
        <Show when={info()?.blocked}>
          {(blocked) => (
            <Banner tone="destructive" icon={<TriangleAlert />}>
              {blocked()}
            </Banner>
          )}
        </Show>
        <Show when={conflicts().length > 0}>
          <Banner tone="conflict" icon={<TriangleAlert />}>
            Already on disk, not managed by kitout: {conflicts().join(", ")}. Applying will ask
            you to overwrite, adopt or skip each one in Changes; nothing is replaced automatically.
          </Banner>
        </Show>
        <Show when={info() && infoError()}>
          {(message) => (
            <Banner tone="destructive">
              <span class="selectable font-mono">{message()}</span>
            </Banner>
          )}
        </Show>

        <Show when={!state() && infoLoading()}>
          <LoadingState label="Reading agent config…" />
        </Show>
        <Show when={!info() && infoError()}>
          {(message) => (
            <ErrorState
              title="Could not read AI agents"
              message={message()}
              action={
                <Button variant="outline" onClick={() => void refresh()}>
                  Try again
                </Button>
              }
            />
          )}
        </Show>

        <Show when={info()}>
          <Show
            when={activeProfile()}
            fallback={
              <div class="p-4 text-xs text-muted-foreground">This host has no profiles.</div>
            }
          >
            <Tabs
              value={tab()}
              onChange={(id) => {
                if (tabIds.includes(id as TabId)) setTab(id as TabId);
              }}
            >
              <TabsList class="mx-4 mt-3 self-start">
                <TabsTrigger value="overview">Overview</TabsTrigger>
                <TabsTrigger value="harnesses">
                  Harnesses
                  <TabsCount value={enabledCount()} />
                  <Show when={conflicts().length > 0}>
                    <span class="size-1.5 rounded-full bg-destructive" title="Has conflicts" />
                  </Show>
                </TabsTrigger>
                <TabsTrigger value="mcp">
                  MCP
                  <TabsCount value={mcpIds().length} />
                </TabsTrigger>
                <TabsTrigger value="providers">
                  Providers
                  <TabsCount value={providerIds().length} />
                </TabsTrigger>
                <TabsTrigger value="skills">
                  Skills
                  <TabsCount value={allSkills().length} />
                </TabsTrigger>
              </TabsList>
            </Tabs>
            <div class="min-h-0 flex-1">
              <Switch>
                <Match when={tab() === "overview"}>
                  <OverviewTab />
                </Match>
                <Match when={tab() === "harnesses"}>
                  <HarnessesTab />
                </Match>
                <Match when={tab() === "mcp"}>
                  <McpTab />
                </Match>
                <Match when={tab() === "providers"}>
                  <ProvidersTab />
                </Match>
                <Match when={tab() === "skills"}>
                  <SkillsTab />
                </Match>
              </Switch>
            </div>
          </Show>
        </Show>

        <Dialog
          open={addHarnessOpen()}
          onOpenChange={(open) => {
            if (!open) closeAddHarness();
            else setAddHarnessOpen(true);
          }}
        >
          <DialogContent class="sm:max-w-md">
            <DialogHeader>
              <DialogTitle>Add custom harness</DialogTitle>
            </DialogHeader>
            <div class="space-y-3">
              <Field label="Harness id" hint="Short identifier written to kitout.yaml.">
                <Input
                  value={newHarness()}
                  onInput={(e) => setNewHarness(e.currentTarget.value)}
                  placeholder="another-harness"
                  aria-label="New harness name"
                  class="font-mono"
                />
              </Field>
              <Field
                label="Skills directory"
                hint="Required for custom harnesses: a ~/… or absolute path."
              >
                <Input
                  value={newDir()}
                  onInput={(e) => setNewDir(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && canAddHarness()) {
                      addHarness();
                      setAddHarnessOpen(false);
                    }
                  }}
                  placeholder="~/.another-agent/skills"
                  aria-label="New harness skills directory"
                  class="font-mono"
                />
              </Field>
              <Show when={newHarness().trim() && allHarnessIds().includes(newHarness().trim())}>
                <div class="text-xs text-destructive">
                  A harness with this id already exists.
                </div>
              </Show>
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
                disabled={!canAddHarness()}
              >
                <Plus /> Add harness
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </div>
    </AgentsProvider>
  );
}
