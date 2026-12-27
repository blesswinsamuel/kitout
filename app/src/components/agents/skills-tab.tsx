import { Download, RefreshCcw } from "lucide-react";
import { ToneBadge } from "@/components/tone-badge";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { DEFAULT_SOURCE } from "@/lib/agents";
import { Field } from "./shared";
import { useAgents } from "./state";

export function SkillsTab() {
  const a = useAgents();
  const scannedSource = a.info?.source ?? DEFAULT_SOURCE;

  return (
    <div className="h-full overflow-y-auto p-4">
      <div className="mx-auto max-w-4xl space-y-4">
        <Card>
          <CardHeader>
            <CardTitle>Skills source</CardTitle>
            <CardDescription>
              Directory in the repo whose subdirectories hold SKILL.md files.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-3">
            <Field
              label="Source directory"
              hint={
                <>
                  Relative to the repo. Leave empty to use{" "}
                  <span className="font-mono">{DEFAULT_SOURCE}</span>.
                </>
              }
            >
              <Input
                value={a.source}
                onChange={(e) => a.setSource(e.target.value)}
                placeholder={DEFAULT_SOURCE}
                aria-label="Skills source"
                className="font-mono"
              />
            </Field>
            {(a.source.trim() || DEFAULT_SOURCE) !== scannedSource && (
              <div className="text-sm text-warning-foreground">
                Save and refresh to rescan the new source.
              </div>
            )}
          </CardContent>
        </Card>

        <Card className="overflow-hidden pb-0">
          <CardHeader>
            <CardTitle>Skills</CardTitle>
            <CardDescription>
              {a.include.length > 0
                ? "Only the checked skills are linked into enabled harnesses."
                : "Every skill is linked into enabled harnesses except the unchecked ones."}
            </CardDescription>
            <CardAction>
              <Badge variant="secondary">
                {a.linkedSkills.length} of {a.allSkills.length} linked
              </Badge>
            </CardAction>
          </CardHeader>

          {a.allSkills.length === 0 ? (
            <div className="space-y-1 border-t p-4 text-xs text-muted-foreground">
              <div>
                No skills found in <span className="font-mono">{scannedSource}</span>.
              </div>
              <div>
                Add a <span className="font-mono">&lt;name&gt;/SKILL.md</span> directory there, then
                refresh. If you just changed the source, save first.
              </div>
            </div>
          ) : (
            <div className="divide-y border-t">
              {a.allSkills.map((skill) => {
                const pinned = a.pinnedSkills.some((p) => p.name === skill.name);
                const inputId = `skill-${skill.name}`;
                return (
                  <div
                    key={skill.name}
                    className="flex items-start gap-3 px-4 py-2.5 text-xs transition-colors hover:bg-muted/40"
                  >
                    <Checkbox
                      id={inputId}
                      className="mt-0.5"
                      checked={a.isSelected(skill.name)}
                      onCheckedChange={(checked) => a.toggleSkill(skill.name, checked === true)}
                    />
                    <label htmlFor={inputId} className="min-w-0 flex-1 cursor-pointer">
                      <span className="flex flex-wrap items-center gap-2">
                        <span className="font-mono font-medium">{skill.name}</span>
                        {pinned && <Badge variant="secondary">upstream</Badge>}
                      </span>
                      {skill.description && (
                        <span className="mt-0.5 block text-xs text-muted-foreground">
                          {skill.description}
                        </span>
                      )}
                    </label>
                  </div>
                );
              })}
            </div>
          )}
        </Card>

        <Card className="overflow-hidden pb-0">
          <CardHeader>
            <CardTitle>Upstream skills</CardTitle>
            <CardDescription>
              Skills pinned to upstream git repositories in kitout.lock.
            </CardDescription>
            <CardAction className="flex flex-wrap justify-end gap-2">
              <Button
                size="sm"
                variant="outline"
                onClick={() => void a.checkSkills()}
                disabled={a.checking || a.updating !== null || a.pinnedSkills.length === 0}
              >
                <RefreshCcw className={a.checking ? "animate-spin" : undefined} />
                Check for updates
              </Button>
              {a.updatable.length > 0 && (
                <Button
                  size="sm"
                  onClick={() => void a.updateSkills(a.updatable)}
                  disabled={a.updating !== null}
                >
                  <Download className={a.updating === "all" ? "animate-pulse" : undefined} />
                  {a.updating === "all" ? "Updating…" : `Update all (${a.updatable.length})`}
                </Button>
              )}
            </CardAction>
          </CardHeader>

          {a.pinnedSkills.length === 0 ? (
            <div className="border-t p-4 text-xs text-muted-foreground">
              No upstream skills pinned in <span className="font-mono">kitout.lock</span>. Local
              skills are managed directly in the repo.
            </div>
          ) : (
            <>
              <div className="divide-y border-t">
                {a.pinnedSkills.map((skill) => {
                  const status = a.statusFor(skill.name);
                  const canUpdate = !skill.dirty && a.needsUpdate(skill.name);
                  return (
                    <div
                      key={skill.name}
                      className="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-4 py-2.5 text-xs"
                    >
                      <span className="w-52 min-w-0 shrink-0">
                        <span className="block truncate font-mono font-medium">{skill.name}</span>
                        <span className="block truncate font-mono text-xs text-muted-foreground">
                          {skill.source}@{skill.ref}
                          {skill.path ? ` · ${skill.path}` : ""}
                        </span>
                      </span>
                      <span className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
                        <ToneBadge tone={skill.present ? "neutral" : "warning"}>
                          {skill.present ? "in repo" : "not in repo"}
                        </ToneBadge>
                        {skill.dirty && <ToneBadge tone="warning">uncommitted</ToneBadge>}
                        <ToneBadge tone={skill.commit ? "neutral" : "warning"}>
                          {a.shortCommit(skill.commit)}
                        </ToneBadge>
                        {status?.state === "up-to-date" && (
                          <ToneBadge tone="success">up to date</ToneBadge>
                        )}
                        {status?.state === "update-available" && (
                          <ToneBadge tone="primary">
                            {a.shortCommit(status.pinned)} → {a.shortCommit(status.latest)}
                          </ToneBadge>
                        )}
                        {status?.state === "unpinned" && (
                          <ToneBadge tone="warning">
                            unpinned · {a.shortCommit(status.latest)}
                          </ToneBadge>
                        )}
                        {status?.state === "error" && (
                          <ToneBadge tone="danger">check failed</ToneBadge>
                        )}
                        {status?.error && (
                          <span
                            className="min-w-0 flex-1 truncate text-xs text-destructive"
                            title={status.error}
                          >
                            {status.error}
                          </span>
                        )}
                      </span>
                      {status && a.needsUpdate(skill.name) && (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={!canUpdate || a.updating !== null}
                          title={
                            skill.dirty
                              ? "Commit or discard local changes before updating"
                              : undefined
                          }
                          onClick={() => void a.updateSkills([skill.name])}
                        >
                          <Download />
                          {a.updating === skill.name ? "Updating…" : "Update"}
                        </Button>
                      )}
                    </div>
                  );
                })}
              </div>
              <div className="border-t px-4 py-2.5 text-xs text-muted-foreground">
                Checking asks git for each branch head. Updating copies the skill from upstream into
                this host&apos;s skills source and moves its pin; review and commit the git diff.
                Skills with uncommitted changes are not replaced.
              </div>
            </>
          )}
        </Card>
      </div>
    </div>
  );
}
