import { Plus, Search, Trash2, TriangleAlert } from "lucide-solid";
import { createEffect, createSignal, For, Index, on, Show } from "solid-js";
import { MCP_TRANSPORTS, stable } from "../../lib/agents";
import type { McpServer, McpTransport, RegistryServer } from "../../lib/api";
import { OptionSelect } from "../option-select";
import { ToneBadge } from "../tone-badge";
import { Alert, AlertDescription } from "../ui/alert";
import { Button } from "../ui/button";
import { Card, CardAction, CardDescription, CardHeader, CardTitle } from "../ui/card";
import { Input } from "../ui/input";
import { Textarea } from "../ui/textarea";
import { Field } from "./shared";
import { useAgents } from "./state";

interface Row {
  key: string;
  value: string;
}

function toRows(map: Record<string, string> | undefined): Row[] {
  return Object.entries(map ?? {}).map(([key, value]) => ({ key, value }));
}

function toRecord(rows: Row[]): Record<string, string> {
  const out: Record<string, string> = {};
  for (const row of rows) {
    const key = row.key.trim();
    if (key) out[key] = row.value.trim();
  }
  return out;
}

/** Env vars or headers edited as key/value rows; empty rows are dropped on save. */
function KeyValueEditor(props: {
  map?: Record<string, string>;
  onChange: (next: Record<string, string>) => void;
  label: string;
  keyPlaceholder: string;
  valuePlaceholder: string;
}) {
  const [rows, setRows] = createSignal<Row[]>(toRows(props.map));
  createEffect(
    on(
      () => props.map,
      (map) => {
        if (stable(toRecord(rows())) === stable(toRecord(toRows(map)))) return;
        setRows(toRows(map));
      },
      { defer: true },
    ),
  );
  const update = (index: number, patch: Partial<Row>) => {
    const next = rows().map((row, i) => (i === index ? { ...row, ...patch } : row));
    setRows(next);
    props.onChange(toRecord(next));
  };
  const add = () => setRows([...rows(), { key: "", value: "" }]);
  const remove = (index: number) => {
    const next = rows().filter((_, i) => i !== index);
    setRows(next);
    props.onChange(toRecord(next));
  };
  return (
    <div class="space-y-1.5">
      <Index each={rows()}>
        {(row, index) => (
          <div class="flex items-center gap-1.5">
            <Input
              value={row().key}
              onInput={(e) => update(index, { key: e.currentTarget.value })}
              placeholder={props.keyPlaceholder}
              aria-label={`${props.label} ${index + 1} name`}
              class="min-w-0 flex-1 font-mono"
            />
            <Input
              value={row().value}
              onInput={(e) => update(index, { value: e.currentTarget.value })}
              placeholder={props.valuePlaceholder}
              aria-label={`${props.label} ${index + 1} value`}
              class="min-w-0 flex-[1.5] font-mono"
            />
            <Button
              size="icon"
              variant="ghost"
              aria-label={`Remove ${props.label} ${index + 1}`}
              onClick={() => remove(index)}
            >
              <Trash2 />
            </Button>
          </div>
        )}
      </Index>
      <Button size="sm" variant="outline" onClick={add}>
        <Plus /> Add {props.label.toLowerCase()}
      </Button>
    </div>
  );
}

function serverSummary(server: McpServer): string {
  if (server.url !== undefined) return server.url || "Remote URL not set";
  return [server.command ?? "", ...(server.args ?? [])].filter(Boolean).join(" ") || "Command not set";
}

function suggestionVars(entry: RegistryServer): string[] {
  const server = entry.suggestion?.server;
  if (!server) return [];
  return [...Object.keys(server.env ?? {}), ...Object.keys(server.headers ?? {})];
}

function RegistryResult(props: { entry: RegistryServer }) {
  const a = useAgents();
  const suggestion = () => props.entry.suggestion;
  const vars = () => suggestionVars(props.entry);
  const kinds = () => {
    const out: string[] = [];
    if (props.entry.remotes.length > 0) out.push("Remote");
    for (const pkg of props.entry.packages) out.push(pkg.registryType);
    return [...new Set(out)];
  };
  return (
    <div class="space-y-2 p-4">
      <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span class="font-mono font-medium">{props.entry.name}</span>
        <Show when={props.entry.title && props.entry.title !== props.entry.name}>
          <span class="text-muted-foreground">{props.entry.title}</span>
        </Show>
        <ToneBadge tone="neutral">v{props.entry.version}</ToneBadge>
        <For each={kinds()}>
          {(kind) => <ToneBadge tone="neutral">{kind}</ToneBadge>}
        </For>
        <Button
          size="sm"
          variant="outline"
          class="ml-auto"
          disabled={!suggestion()}
          title={
            suggestion()
              ? `Add as agents.mcp.${suggestion()!.name}`
              : "No runnable package or remote; add it manually below"
          }
          onClick={() => a.addRegistryServer(props.entry)}
        >
          <Plus /> Add
        </Button>
      </div>
      <Show when={props.entry.description}>
        {(description) => (
          <div class="text-xs text-muted-foreground">{description()}</div>
        )}
      </Show>
      <Show
        when={suggestion()}
        fallback={
          <div class="text-xs text-muted-foreground">
            No runnable package or remote; kitout cannot add this automatically.
          </div>
        }
      >
        {(suggested) => (
          <div class="space-y-1">
            <div class="flex flex-wrap items-center gap-1.5 text-xs">
              <ToneBadge tone={suggested().server.url !== undefined ? "primary" : "success"}>
                {suggested().server.url !== undefined ? "Remote" : "Local"}
              </ToneBadge>
              <span class="min-w-0 flex-1 truncate font-mono text-muted-foreground">
                {serverSummary(suggested().server)}
              </span>
            </div>
            <Show when={vars().length > 0}>
              <div class="text-xs text-muted-foreground">
                Needs{" "}
                <For each={vars()}>
                  {(name, index) => (
                    <>
                      {index() > 0 ? ", " : ""}
                      <span class="font-mono">{name}</span>
                    </>
                  )}
                </For>
              </div>
            </Show>
          </div>
        )}
      </Show>
    </div>
  );
}

export function McpTab() {
  const a = useAgents();

  return (
    <div class="h-full overflow-y-auto p-4 sm:p-5">
      <div class="mx-auto max-w-4xl space-y-4">
        <Card class="gap-0">
          <CardHeader class="border-b">
            <CardTitle>MCP servers</CardTitle>
            <CardDescription>
              Shared model-context servers. Applied to every enabled harness that supports MCP;
              saved to agents.mcp in kitout.yaml.
            </CardDescription>
          </CardHeader>
          <div class="flex flex-wrap items-center gap-1.5 border-b px-4 py-2 text-xs">
            <span class="font-medium text-muted-foreground">Applies to</span>
            <Show
              when={a.enabledHarnesses().length > 0}
              fallback={
                <span class="text-muted-foreground">
                  No harnesses enabled yet. Turn one on in Harnesses to receive these servers.
                </span>
              }
            >
              <For each={a.enabledHarnesses()}>
                {(harness) => (
                  <ToneBadge
                    tone={harness.mcpConfig ? "success" : "warning"}
                    title={
                      harness.mcpConfig
                        ? `Merged into ${harness.mcpConfig}`
                        : "This harness has no MCP config; servers are skipped"
                    }
                  >
                    {harness.label}
                    <Show when={harness.mcpConfig}>
                      {(config) => <span class="font-mono font-normal"> · {config()}</span>}
                    </Show>
                  </ToneBadge>
                )}
              </For>
            </Show>
          </div>
          <Show when={a.enabledHarnesses().some((h) => !h.mcpConfig)}>
            <div class="border-b px-4 py-2 text-xs text-muted-foreground">
              Harnesses marked in warning have no MCP config; only supported harnesses receive
              these servers.
            </div>
          </Show>
          <Show when={a.mcpIds().length === 0}>
            <div class="p-4 text-muted-foreground">
              No MCP servers yet. Search the official registry below or add one manually.
            </div>
          </Show>
          <Show when={a.mcpIds().length > 0}>
            <div class="divide-y">
              <For each={a.mcpIds()}>
                {(id) => {
                  const server = () => a.draft().mcp?.[id];
                  return (
                    <Show when={server()}>
                      {(s) => (
                        <div class="space-y-3 p-4">
                          <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
                            <span class="font-mono font-medium">{id}</span>
                            <ToneBadge tone={s().url !== undefined ? "primary" : "success"}>
                              {s().url !== undefined ? "Remote" : "Local"}
                            </ToneBadge>
                            <span class="min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground">
                              {serverSummary(s())}
                            </span>
                            <Button
                              size="icon"
                              variant="ghost"
                              class="ml-auto"
                              aria-label={`Remove MCP server ${id}`}
                              title="Remove server"
                              onClick={() => a.removeMcpServer(id)}
                            >
                              <Trash2 />
                            </Button>
                          </div>
                          <div class="grid gap-3 sm:grid-cols-2">
                            <Field label="Connection">
                              <OptionSelect
                                value={s().url !== undefined ? "remote" : "stdio"}
                                onChange={(mode) =>
                                  a.setMcpMode(id, mode === "remote" ? "remote" : "stdio")
                                }
                                ariaLabel={`${id} connection type`}
                                options={[
                                  { value: "stdio", label: "Local (stdio)" },
                                  { value: "remote", label: "Remote (HTTP / SSE)" },
                                ]}
                                class="w-full"
                              />
                            </Field>
                            <Show
                              when={s().url !== undefined}
                              fallback={
                                <Field label="Command">
                                  <Input
                                    value={s().command ?? ""}
                                    onInput={(e) =>
                                      a.setMcpServer(id, (current) => ({
                                        ...current,
                                        command: e.currentTarget.value,
                                      }))
                                    }
                                    placeholder="npx"
                                    aria-label={`${id} command`}
                                    class="font-mono"
                                  />
                                </Field>
                              }
                            >
                              <Field label="URL">
                                <Input
                                  value={s().url ?? ""}
                                  onInput={(e) =>
                                    a.setMcpServer(id, (current) => ({
                                      ...current,
                                      url: e.currentTarget.value,
                                    }))
                                  }
                                  placeholder="https://mcp.example.com/mcp"
                                  aria-label={`${id} URL`}
                                  class="font-mono"
                                />
                              </Field>
                            </Show>
                          </div>
                          <Show
                            when={s().url !== undefined}
                            fallback={
                              <>
                                <Field label="Arguments" hint="One argument per line.">
                                  <Textarea
                                    value={(s().args ?? []).join("\n")}
                                    onInput={(e) => a.setMcpArgs(id, e.currentTarget.value)}
                                    placeholder={"-y\n@modelcontextprotocol/server-everything"}
                                    aria-label={`${id} arguments`}
                                    class="min-h-16 font-mono text-xs"
                                  />
                                </Field>
                                <Field
                                  label="Environment"
                                  hint="Values can be literals or secret refs, resolved only at apply time."
                                >
                                  <KeyValueEditor
                                    map={s().env}
                                    onChange={(env) =>
                                      a.setMcpServer(id, (current) => ({ ...current, env }))
                                    }
                                    label={`${id} environment`}
                                    keyPlaceholder="NAME"
                                    valuePlaceholder="value or dotenv://~/.env#NAME"
                                  />
                                </Field>
                              </>
                            }
                          >
                            <>
                            <div class="grid gap-3 sm:grid-cols-2">
                              <Field label="Transport" hint="Default is streamable HTTP.">
                                <OptionSelect
                                  value={s().transport ?? ""}
                                  onChange={(value) =>
                                    a.setMcpServer(id, (current) => {
                                      const next = { ...current };
                                      if (value) next.transport = value as McpTransport;
                                      else delete next.transport;
                                      return next;
                                    })
                                  }
                                  ariaLabel={`${id} transport`}
                                  options={[
                                    { value: "", label: "Default (streamable HTTP)" },
                                    ...MCP_TRANSPORTS,
                                  ]}
                                  class="w-full"
                                />
                              </Field>
                            </div>
                            <Field
                              label="Headers"
                              hint="Values can be literals or secret refs, resolved only at apply time."
                            >
                              <KeyValueEditor
                                map={s().headers}
                                onChange={(headers) =>
                                  a.setMcpServer(id, (current) => ({ ...current, headers }))
                                }
                                label={`${id} header`}
                                keyPlaceholder="Authorization"
                                valuePlaceholder="Bearer … or dotenv://~/.env#TOKEN"
                              />
                            </Field>
                            </>
                          </Show>
                        </div>
                      )}
                    </Show>
                  );
                }}
              </For>
            </div>
          </Show>
          <div class="space-y-1.5 border-t px-4 py-3">
            <div class="font-medium text-muted-foreground">Add server manually</div>
            <div class="flex flex-wrap items-center gap-2">
              <Input
                value={a.newMcpName()}
                onInput={(e) => a.setNewMcpName(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && a.canAddMcp()) a.addManualMcp();
                }}
                placeholder="server-name"
                aria-label="New MCP server name"
                class="min-w-52 flex-1 font-mono sm:max-w-80"
              />
              <Button size="sm" variant="outline" onClick={a.addManualMcp} disabled={!a.canAddMcp()}>
                <Plus /> Add server
              </Button>
            </div>
            <Show when={a.newMcpName().trim() && !a.canAddMcp()}>
              <div class="text-xs text-destructive">
                {a.draft().mcp?.[a.newMcpName().trim()]
                  ? "A server with this name already exists."
                  : "Use letters, digits, dashes or underscores only."}
              </div>
            </Show>
          </div>
          <div class="border-t px-4 py-2 text-muted-foreground">
            Env and header values may use <span class="font-mono">dotenv://~/.env#NAME</span>,{" "}
            <span class="font-mono">keychain://service/account</span> or{" "}
            <span class="font-mono">op://vault/item/field</span>; refs are resolved only at apply
            time, and files that receive a resolved secret are written with mode 0600.
          </div>
        </Card>

        <Card class="gap-0">
          <CardHeader class="border-b">
            <CardTitle>Official MCP registry</CardTitle>
            <CardDescription>
              Search registry.modelcontextprotocol.io for servers and add them to every enabled
              harness. kitout contacts the registry only when you search.
            </CardDescription>
          </CardHeader>
          <div class="p-4">
            <form
              class="flex flex-wrap items-center gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                void a.searchMcpRegistry();
              }}
            >
              <Input
                value={a.mcpQuery()}
                onInput={(e) => a.setMcpQuery(e.currentTarget.value)}
                placeholder="Search servers, e.g. github, filesystem, postgres"
                aria-label="Search MCP registry"
                class="min-w-52 flex-1"
              />
              <Button type="submit" size="sm" disabled={a.mcpSearching()}>
                <Search /> {a.mcpSearching() ? "Searching…" : "Search"}
              </Button>
            </form>
            <Show when={a.mcpSearchError()}>
              {(message) => (
                <div class="mt-3">
                  <Alert variant="destructive">
                    <TriangleAlert />
                    <AlertDescription class="selectable">{message()}</AlertDescription>
                  </Alert>
                </div>
              )}
            </Show>
          </div>
          <Show when={a.mcpResults()}>
            {(results) => (
              <Show
                when={results().servers.length > 0}
                fallback={
                  <div class="border-t px-4 py-3 text-xs text-muted-foreground">
                    No servers found{results().query ? ` for “${results().query}”` : ""}.
                  </div>
                }
              >
                <div class="divide-y border-t">
                  <For each={results().servers}>
                    {(entry) => <RegistryResult entry={entry} />}
                  </For>
                </div>
              </Show>
            )}
          </Show>
          <div class="border-t px-4 py-2 text-muted-foreground">
            Suggestions are starting points: local packages use npx / uvx / docker, and remote
            servers use their URL and headers. Required secrets are added as{" "}
            <span class="font-mono">dotenv://~/.env#NAME</span> refs; review them after adding.
          </div>
        </Card>
      </div>
    </div>
  );
}
