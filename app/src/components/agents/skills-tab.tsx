import { Download, RefreshCcw } from "lucide-solid";
import { For, Show } from "solid-js";
import { DEFAULT_SOURCE } from "../../lib/agents";
import { ToneBadge } from "../tone-badge";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "../ui/card";
import { Checkbox } from "../ui/checkbox";
import { Input } from "../ui/input";
import { Field } from "./shared";
import { useAgents } from "./state";

export function SkillsTab() {
  const a = useAgents();
  const scannedSource = () => a.info()?.source ?? DEFAULT_SOURCE;

  return (
    <div class="h-full overflow-y-auto p-4 sm:p-5">
      <div class="mx-auto max-w-4xl space-y-4">
        <Card class="gap-0">
          <CardHeader class="border-b">
            <CardTitle>Skills source</CardTitle>
            <CardDescription>
              Directory in the repo whose subdirectories hold SKILL.md files.
            </CardDescription>
          </CardHeader>
          <CardContent class="space-y-2 pt-4">
            <Field
              label="Source directory"
              hint={
                <>
                  Relative to the repo. Leave empty to use{" "}
                  <span class="font-mono">{DEFAULT_SOURCE}</span>.
                </>
              }
            >
              <Input
                value={a.source()}
                onInput={(e) => a.setSource(e.currentTarget.value)}
                placeholder={DEFAULT_SOURCE}
                aria-label="Skills source"
                class="font-mono"
              />
            </Field>
            <Show when={(a.source().trim() || DEFAULT_SOURCE) !== scannedSource()}>
              <div class="text-[11px] text-warning-foreground">
                Save and refresh to rescan the new source.
              </div>
            </Show>
          </CardContent>
        </Card>

        <Card class="gap-0">
          <CardHeader class="border-b">
            <CardTitle>Skills</CardTitle>
            <CardDescription>
              {a.include().length > 0
                ? "Only the checked skills are linked into enabled harnesses."
                : "Every skill is linked into enabled harnesses except the unchecked ones."}
            </CardDescription>
            <CardAction>
              <Badge variant="secondary">
                {a.linkedSkills().length} of {a.allSkills().length} linked
              </Badge>
            </CardAction>
          </CardHeader>
          <Show
            when={a.allSkills().length > 0}
            fallback={
              <div class="space-y-1 p-4 text-xs text-muted-foreground">
                <div>
                  No skills found in <span class="font-mono">{scannedSource()}</span>.
                </div>
                <div>
                  Add a <span class="font-mono">&lt;name&gt;/SKILL.md</span> directory there, then
                  refresh. If you just changed the source, save first.
                </div>
              </div>
            }
          >
            <div class="divide-y">
              <For each={a.allSkills()}>
                {(skill) => {
                  const pinned = () => a.pinnedSkills().some((p) => p.name === skill.name);
                  const inputId = () => `skill-${skill.name}`;
                  return (
                    <div class="flex items-start gap-3 px-4 py-2.5 transition-colors hover:bg-accent/40">
                      <Checkbox
                        id={inputId()}
                        class="mt-0.5"
                        checked={a.isSelected(skill.name)}
                        onChange={(on) => a.toggleSkill(skill.name, on)}
                      />
                      <label for={inputId()} class="min-w-0 flex-1 cursor-pointer">
                        <span class="flex flex-wrap items-center gap-1.5">
                          <span class="font-mono text-[12px]">{skill.name}</span>
                          <Show when={pinned()}>
                            <Badge variant="secondary">upstream</Badge>
                          </Show>
                        </span>
                        <Show when={skill.description}>
                          <span class="mt-0.5 block text-[11px] text-muted-foreground">
                            {skill.description}
                          </span>
                        </Show>
                      </label>
                    </div>
                  );
                }}
              </For>
            </div>
          </Show>
        </Card>

        <Card class="gap-0">
          <CardHeader class="border-b">
            <CardTitle>Upstream skills</CardTitle>
            <CardDescription>Skills pinned to upstream git repositories in loadout.lock.</CardDescription>
            <CardAction class="flex flex-wrap justify-end gap-1.5">
              <Button
                size="sm"
                variant="outline"
                onClick={() => void a.checkSkills()}
                disabled={a.checking() || a.updating() !== null || a.pinnedSkills().length === 0}
              >
                <RefreshCcw class={a.checking() ? "animate-spin" : ""} />
                Check for updates
              </Button>
              <Show when={a.updatable().length > 0}>
                <Button
                  size="sm"
                  onClick={() => void a.updateSkills(a.updatable())}
                  disabled={a.updating() !== null}
                >
                  <Download class={a.updating() === "all" ? "animate-pulse" : ""} />
                  {a.updating() === "all"
                    ? "Updating…"
                    : `Update all (${a.updatable().length})`}
                </Button>
              </Show>
            </CardAction>
          </CardHeader>
          <Show
            when={a.pinnedSkills().length > 0}
            fallback={
              <div class="p-4 text-xs text-muted-foreground">
                No upstream skills pinned in <span class="font-mono">loadout.lock</span>. Local
                skills are managed directly in the repo.
              </div>
            }
          >
            <div class="divide-y">
              <For each={a.pinnedSkills()}>
                {(skill) => {
                  const status = () => a.statusFor(skill.name);
                  const canUpdate = () => !skill.dirty && a.needsUpdate(skill.name);
                  return (
                    <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-4 py-2.5">
                      <span class="w-52 min-w-0 shrink-0">
                        <span class="block truncate font-mono text-[12px]">{skill.name}</span>
                        <span class="block truncate font-mono text-[11px] text-muted-foreground">
                          {skill.source}@{skill.ref}
                          {skill.path ? ` · ${skill.path}` : ""}
                        </span>
                      </span>
                      <span class="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
                        <ToneBadge tone={skill.present ? "neutral" : "warning"}>
                          {skill.present ? "in repo" : "not in repo"}
                        </ToneBadge>
                        <Show when={skill.dirty}>
                          <ToneBadge tone="warning">uncommitted</ToneBadge>
                        </Show>
                        <ToneBadge tone={skill.commit ? "neutral" : "warning"}>
                          {a.shortCommit(skill.commit)}
                        </ToneBadge>
                        <Show when={status()}>
                          {(current) => (
                            <>
                              <Show when={current().state === "up-to-date"}>
                                <ToneBadge tone="success">up to date</ToneBadge>
                              </Show>
                              <Show when={current().state === "update-available"}>
                                <ToneBadge tone="primary">
                                  {a.shortCommit(current().pinned)} →{" "}
                                  {a.shortCommit(current().latest)}
                                </ToneBadge>
                              </Show>
                              <Show when={current().state === "unpinned"}>
                                <ToneBadge tone="warning">
                                  unpinned · {a.shortCommit(current().latest)}
                                </ToneBadge>
                              </Show>
                              <Show when={current().state === "error"}>
                                <ToneBadge tone="danger">check failed</ToneBadge>
                              </Show>
                            </>
                          )}
                        </Show>
                        <Show when={status()?.error}>
                          {(message) => (
                            <span
                              class="selectable min-w-0 flex-1 truncate text-[11px] text-destructive"
                              title={message()}
                            >
                              {message()}
                            </span>
                          )}
                        </Show>
                      </span>
                      <Show when={status() && a.needsUpdate(skill.name)}>
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={!canUpdate() || a.updating() !== null}
                          title={
                            skill.dirty
                              ? "Commit or discard local changes before updating"
                              : undefined
                          }
                          onClick={() => void a.updateSkills([skill.name])}
                        >
                          <Download />
                          {a.updating() === skill.name ? "Updating…" : "Update"}
                        </Button>
                      </Show>
                    </div>
                  );
                }}
              </For>
            </div>
            <div class="border-t px-4 py-2 text-[11px] text-muted-foreground">
              Checking asks git for each branch head. Updating copies the skill from upstream into
              this host's skills source and moves its pin; review and commit the git diff. Skills
              with uncommitted changes are not replaced.
            </div>
          </Show>
        </Card>
      </div>
    </div>
  );
}
