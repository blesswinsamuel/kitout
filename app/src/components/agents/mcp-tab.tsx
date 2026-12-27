import { useEffect, useState } from "react";
import { Plus, Search, Trash2, TriangleAlert } from "lucide-react";
import { OptionSelect } from "@/components/option-select";
import { ToneBadge } from "@/components/tone-badge";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { MCP_TRANSPORTS, stable } from "@/lib/agents";
import type { McpServer, McpTransport, RegistryServer } from "@/lib/api";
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

function KeyValueEditor({
  map,
  onChange,
  label,
  keyPlaceholder,
  valuePlaceholder,
}: {
  map?: Record<string, string>;
  onChange: (next: Record<string, string>) => void;
  label: string;
  keyPlaceholder: string;
  valuePlaceholder: string;
}) {
  const [rows, setRows] = useState<Row[]>(() => toRows(map));

  useEffect(() => {
    setRows((prev) => {
      if (stable(toRecord(prev)) === stable(toRecord(toRows(map)))) return prev;
      return toRows(map);
    });
  }, [map]);

  const update = (index: number, patch: Partial<Row>) => {
    const next = rows.map((row, i) => (i === index ? { ...row, ...patch } : row));
    setRows(next);
    onChange(toRecord(next));
  };

  const add = () => setRows((prev) => [...prev, { key: "", value: "" }]);
  const remove = (index: number) => {
    const next = rows.filter((_, i) => i !== index);
    setRows(next);
    onChange(toRecord(next));
  };

  return (
    <div className="space-y-1.5">
      {rows.map((row, index) => (
        <div key={index} className="flex items-center gap-1.5">
          <Input
            value={row.key}
            onChange={(e) => update(index, { key: e.target.value })}
            placeholder={keyPlaceholder}
            aria-label={`${label} ${index + 1} name`}
            className="h-9 min-w-0 flex-1 font-mono text-xs md:h-8"
          />
          <Input
            value={row.value}
            onChange={(e) => update(index, { value: e.target.value })}
            placeholder={valuePlaceholder}
            aria-label={`${label} ${index + 1} value`}
            className="h-9 min-w-0 flex-[1.5] font-mono text-xs md:h-8"
          />
          <Button
            size="icon"
            variant="ghost"
            className="size-8 shrink-0 md:size-7"
            aria-label={`Remove ${label} ${index + 1}`}
            onClick={() => remove(index)}
          >
            <Trash2 className="size-3.5" />
          </Button>
        </div>
      ))}
      <Button size="sm" variant="outline" onClick={add}>
        <Plus className="size-3.5" /> Add {label.toLowerCase()}
      </Button>
    </div>
  );
}

function serverSummary(server: McpServer): string {
  if (server.url !== undefined) return server.url || "Remote URL not set";
  return (
    [server.command ?? "", ...(server.args ?? [])].filter(Boolean).join(" ") || "Command not set"
  );
}

function suggestionVars(entry: RegistryServer): string[] {
  const server = entry.suggestion?.server;
  if (!server) return [];
  return [...Object.keys(server.env ?? {}), ...Object.keys(server.headers ?? {})];
}

function RegistryResult({ entry }: { entry: RegistryServer }) {
  const a = useAgents();
  const suggestion = entry.suggestion;
  const vars = suggestionVars(entry);
  const kinds = (() => {
    const out: string[] = [];
    if (entry.remotes.length > 0) out.push("Remote");
    for (const pkg of entry.packages) out.push(pkg.registryType);
    return [...new Set(out)];
  })();

  return (
    <div className="space-y-2 p-4 text-xs">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span className="font-mono font-medium">{entry.name}</span>
        {entry.title && entry.title !== entry.name && (
          <span className="text-muted-foreground">{entry.title}</span>
        )}
        <ToneBadge tone="neutral">v{entry.version}</ToneBadge>
        {kinds.map((kind) => (
          <ToneBadge key={kind} tone="neutral">
            {kind}
          </ToneBadge>
        ))}
        <Button
          size="sm"
          variant="outline"
          className="ml-auto h-7 px-2 text-xs"
          disabled={!suggestion}
          title={
            suggestion
              ? `Add as agents.mcp.${suggestion.name}`
              : "No runnable package or remote; add it manually below"
          }
          onClick={() => a.addRegistryServer(entry)}
        >
          <Plus className="size-3.5" /> Add
        </Button>
      </div>
      {entry.description && <div className="text-muted-foreground">{entry.description}</div>}
      {suggestion ? (
        <div className="space-y-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <ToneBadge tone={suggestion.server.url !== undefined ? "primary" : "success"}>
              {suggestion.server.url !== undefined ? "Remote" : "Local"}
            </ToneBadge>
            <span className="min-w-0 flex-1 truncate font-mono text-muted-foreground">
              {serverSummary(suggestion.server)}
            </span>
          </div>
          {vars.length > 0 && (
            <div className="text-muted-foreground">
              Needs{" "}
              {vars.map((name, index) => (
                <span key={name}>
                  {index > 0 ? ", " : ""}
                  <span className="font-mono">{name}</span>
                </span>
              ))}
            </div>
          )}
        </div>
      ) : (
        <div className="text-muted-foreground">
          No runnable package or remote; kitout cannot add this automatically.
        </div>
      )}
    </div>
  );
}

export function McpTab() {
  const a = useAgents();

  return (
    <div className="h-full overflow-y-auto p-4 sm:p-5">
      <div className="mx-auto max-w-4xl space-y-4">
        <Card className="gap-0 py-0">
          <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
            <CardTitle className="text-sm">MCP servers</CardTitle>
            <CardDescription className="text-xs">
              Shared model-context servers. Applied to every enabled harness that supports MCP;
              saved to agents.mcp in kitout.yaml.
            </CardDescription>
          </CardHeader>

          <div className="flex flex-wrap items-center gap-1.5 border-b px-4 py-2.5 text-xs">
            <span className="font-medium text-muted-foreground">Applies to</span>
            {a.enabledHarnesses.length === 0 ? (
              <span className="text-muted-foreground">
                No harnesses enabled yet. Turn one on in Harnesses to receive these servers.
              </span>
            ) : (
              a.enabledHarnesses.map((harness) => (
                <ToneBadge
                  key={harness.id}
                  tone={harness.mcpConfig ? "success" : "warning"}
                  title={
                    harness.mcpConfig
                      ? `Merged into ${harness.mcpConfig}`
                      : "This harness has no MCP config; servers are skipped"
                  }
                >
                  {harness.label}
                  {harness.mcpConfig && (
                    <span className="font-mono font-normal"> · {harness.mcpConfig}</span>
                  )}
                </ToneBadge>
              ))
            )}
          </div>

          {a.enabledHarnesses.some((h) => !h.mcpConfig) && (
            <div className="border-b px-4 py-2 text-xs text-muted-foreground">
              Harnesses marked in warning have no MCP config; only supported harnesses receive these
              servers.
            </div>
          )}

          {a.mcpIds.length === 0 ? (
            <div className="p-4 text-xs text-muted-foreground">
              No MCP servers yet. Search the official registry below or add one manually.
            </div>
          ) : (
            <div className="divide-y">
              {a.mcpIds.map((id) => {
                const s = a.draft.mcp?.[id];
                if (!s) return null;
                const isRemote = s.url !== undefined;
                return (
                  <div key={id} className="space-y-3 p-4 text-xs">
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                      <span className="font-mono font-medium">{id}</span>
                      <ToneBadge tone={isRemote ? "primary" : "success"}>
                        {isRemote ? "Remote" : "Local"}
                      </ToneBadge>
                      <span className="min-w-0 flex-1 truncate font-mono text-muted-foreground">
                        {serverSummary(s)}
                      </span>
                      <Button
                        size="icon"
                        variant="ghost"
                        className="ml-auto size-7"
                        aria-label={`Remove MCP server ${id}`}
                        title="Remove server"
                        onClick={() => a.removeMcpServer(id)}
                      >
                        <Trash2 className="size-3.5" />
                      </Button>
                    </div>

                    <div className="grid gap-3 sm:grid-cols-2">
                      <Field label="Connection">
                        <OptionSelect
                          value={isRemote ? "remote" : "stdio"}
                          onChange={(mode) =>
                            a.setMcpMode(id, mode === "remote" ? "remote" : "stdio")
                          }
                          ariaLabel={`${id} connection type`}
                          options={[
                            { value: "stdio", label: "Local (stdio)" },
                            { value: "remote", label: "Remote (HTTP / SSE)" },
                          ]}
                          className="w-full"
                        />
                      </Field>
                      {isRemote ? (
                        <Field label="URL">
                          <Input
                            value={s.url ?? ""}
                            onChange={(e) =>
                              a.setMcpServer(id, (cur) => ({ ...cur, url: e.target.value }))
                            }
                            placeholder="https://mcp.example.com/mcp"
                            aria-label={`${id} URL`}
                            className="h-9 font-mono text-xs md:h-8"
                          />
                        </Field>
                      ) : (
                        <Field label="Command">
                          <Input
                            value={s.command ?? ""}
                            onChange={(e) =>
                              a.setMcpServer(id, (cur) => ({ ...cur, command: e.target.value }))
                            }
                            placeholder="npx"
                            aria-label={`${id} command`}
                            className="h-9 font-mono text-xs md:h-8"
                          />
                        </Field>
                      )}
                    </div>

                    {isRemote ? (
                      <>
                        <div className="grid gap-3 sm:grid-cols-2">
                          <Field label="Transport" hint="Default is streamable HTTP.">
                            <OptionSelect
                              value={s.transport ?? ""}
                              onChange={(value) =>
                                a.setMcpServer(id, (cur) => {
                                  const next = { ...cur };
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
                              className="w-full"
                            />
                          </Field>
                        </div>
                        <Field
                          label="Headers"
                          hint="Values can be literals or secret refs, resolved only at apply time."
                        >
                          <KeyValueEditor
                            map={s.headers}
                            onChange={(headers) =>
                              a.setMcpServer(id, (cur) => ({ ...cur, headers }))
                            }
                            label={`${id} header`}
                            keyPlaceholder="Authorization"
                            valuePlaceholder="Bearer … or dotenv://~/.env#TOKEN"
                          />
                        </Field>
                      </>
                    ) : (
                      <>
                        <Field label="Arguments" hint="One argument per line.">
                          <Textarea
                            value={(s.args ?? []).join("\n")}
                            onChange={(e) => a.setMcpArgs(id, e.target.value)}
                            placeholder={"-y\n@modelcontextprotocol/server-everything"}
                            aria-label={`${id} arguments`}
                            className="min-h-16 font-mono text-xs"
                          />
                        </Field>
                        <Field
                          label="Environment"
                          hint="Values can be literals or secret refs, resolved only at apply time."
                        >
                          <KeyValueEditor
                            map={s.env}
                            onChange={(env) => a.setMcpServer(id, (cur) => ({ ...cur, env }))}
                            label={`${id} environment`}
                            keyPlaceholder="NAME"
                            valuePlaceholder="value or dotenv://~/.env#NAME"
                          />
                        </Field>
                      </>
                    )}
                  </div>
                );
              })}
            </div>
          )}

          <div className="space-y-2 border-t px-4 py-3 text-xs">
            <div className="font-medium text-muted-foreground">Add server manually</div>
            <div className="flex flex-wrap items-center gap-2">
              <Input
                value={a.newMcpName}
                onChange={(e) => a.setNewMcpName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && a.canAddMcp) a.addManualMcp();
                }}
                placeholder="server-name"
                aria-label="New MCP server name"
                className="h-9 min-w-52 flex-1 font-mono text-xs sm:max-w-80 md:h-8"
              />
              <Button size="sm" variant="outline" onClick={a.addManualMcp} disabled={!a.canAddMcp}>
                <Plus className="size-3.5" /> Add server
              </Button>
            </div>
            {a.newMcpName.trim() && !a.canAddMcp && (
              <div className="text-xs text-destructive">
                {a.draft.mcp?.[a.newMcpName.trim()]
                  ? "A server with this name already exists."
                  : "Use letters, digits, dashes or underscores only."}
              </div>
            )}
          </div>

          <div className="border-t px-4 py-2.5 text-xs text-muted-foreground">
            Env and header values may use <span className="font-mono">dotenv://~/.env#NAME</span>,{" "}
            <span className="font-mono">keychain://service/account</span> or{" "}
            <span className="font-mono">op://vault/item/field</span>; refs are resolved only at
            apply time, and files that receive a resolved secret are written with mode 0600.
          </div>
        </Card>

        <Card className="gap-0 py-0">
          <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
            <CardTitle className="text-sm">Official MCP registry</CardTitle>
            <CardDescription className="text-xs">
              Search registry.modelcontextprotocol.io for servers and add them to every enabled
              harness. kitout contacts the registry only when you search.
            </CardDescription>
          </CardHeader>
          <div className="p-4">
            <form
              className="flex flex-wrap items-center gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                void a.searchMcpRegistry();
              }}
            >
              <Input
                value={a.mcpQuery}
                onChange={(e) => a.setMcpQuery(e.target.value)}
                placeholder="Search servers, e.g. github, filesystem, postgres"
                aria-label="Search MCP registry"
                className="h-9 min-w-52 flex-1 text-xs md:h-8"
              />
              <Button type="submit" size="sm" disabled={a.mcpSearching}>
                <Search className="size-3.5" />
                {a.mcpSearching ? "Searching…" : "Search"}
              </Button>
            </form>
            {a.mcpSearchError && (
              <div className="mt-3">
                <Alert variant="destructive">
                  <TriangleAlert className="size-4" />
                  <AlertDescription className="text-xs">{a.mcpSearchError}</AlertDescription>
                </Alert>
              </div>
            )}
          </div>
          {a.mcpResults && (
            a.mcpResults.servers.length === 0 ? (
              <div className="border-t px-4 py-3 text-xs text-muted-foreground">
                No servers found{a.mcpResults.query ? ` for “${a.mcpResults.query}”` : ""}.
              </div>
            ) : (
              <div className="divide-y border-t">
                {a.mcpResults.servers.map((entry) => (
                  <RegistryResult key={`${entry.name}-${entry.version}`} entry={entry} />
                ))}
              </div>
            )
          )}
          <div className="border-t px-4 py-2.5 text-xs text-muted-foreground">
            Suggestions are starting points: local packages use npx / uvx / docker, and remote
            servers use their URL and headers. Required secrets are added as{" "}
            <span className="font-mono">dotenv://~/.env#NAME</span> refs; review them after adding.
          </div>
        </Card>
      </div>
    </div>
  );
}
