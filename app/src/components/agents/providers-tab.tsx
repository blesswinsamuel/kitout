import { useMemo, useState } from "react";
import { Activity, Plus, RefreshCcw, Trash2, TriangleAlert } from "lucide-react";
import { OptionSelect } from "@/components/option-select";
import { SearchableCombobox } from "@/components/searchable-combobox";
import { ToneBadge } from "@/components/tone-badge";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardAction, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { apiLabel, PROVIDER_APIS } from "@/lib/agents";
import { api, errorMessage, type Provider, type ProviderApi, type ProviderTestResult } from "@/lib/api";
import { Field } from "./shared";
import { useAgents } from "./state";

export function ProvidersTab() {
  const a = useAgents();
  const [testing, setTesting] = useState<string | null>(null);
  const [testResults, setTestResults] = useState<Record<string, ProviderTestResult>>({});

  const testProvider = async (id: string, provider: Provider) => {
    setTesting(id);
    try {
      const res = await api.testProvider(provider);
      setTestResults((prev) => ({ ...prev, [id]: res }));
    } catch (e) {
      setTestResults((prev) => ({
        ...prev,
        [id]: {
          ok: false,
          url: provider.baseUrl,
          latencyMs: 0,
          modelCount: null,
          sampleModels: [],
          error: errorMessage(e),
        },
      }));
    } finally {
      setTesting(null);
    }
  };

  const providerComboboxOptions = useMemo(
    () =>
      a.addableProviders.map((p) => ({
        value: p.id,
        label: p.name,
        hint: p.id,
      })),
    [a.addableProviders],
  );

  return (
    <div className="h-full overflow-y-auto p-4">
      <div className="mx-auto max-w-4xl space-y-4">
        <Card className="overflow-hidden pb-0">
          <CardHeader>
            <CardTitle>Providers</CardTitle>
            <CardDescription>
              Endpoints harnesses can use. Keys are secret refs, resolved only at apply time.
            </CardDescription>
            <CardAction>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void a.loadCatalog(true)}
                disabled={a.catalogLoading}
              >
                <RefreshCcw className={a.catalogLoading ? "animate-spin" : undefined} />
                Update catalog
              </Button>
            </CardAction>
          </CardHeader>

          {a.catalogError && (
            <div className="border-t px-4 py-2.5">
              <Alert variant="destructive">
                <TriangleAlert />
                <AlertDescription>
                  models.dev catalog unavailable: {a.catalogError}
                </AlertDescription>
              </Alert>
            </div>
          )}

          {a.providerIds.length === 0 ? (
            <div className="border-t p-4 text-xs text-muted-foreground">
              No providers yet. Add one below; picking a models.dev provider fills its API, base URL
              and default key reference.
            </div>
          ) : (
            <div className="divide-y border-t">
              {a.providerIds.map((id) => {
                const p = a.draft.providers?.[id];
                if (!p) return null;
                const entry = a.catalogById.get(id);
                const usage = a.providerUsage(id);
                const test = testResults[id];
                return (
                  <div key={id} className="space-y-3 p-4">
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
                      <span className="font-mono font-medium">{id}</span>
                      <span className="text-muted-foreground">{apiLabel(p.api)}</span>
                      {entry && (
                        <ToneBadge
                          tone="neutral"
                          title={`${entry.models.length} models in models.dev`}
                        >
                          {entry.models.length} models
                        </ToneBadge>
                      )}
                      {usage.length > 0 && (
                        <span className="min-w-0 truncate text-xs text-muted-foreground">
                          Used by {usage.join(", ")}
                        </span>
                      )}
                      <div className="ml-auto flex items-center gap-1">
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={testing !== null || !p.baseUrl.trim()}
                          onClick={() => void testProvider(id, p)}
                          title="Ping /models endpoint with in-memory secret resolution"
                        >
                          <Activity className={testing === id ? "animate-pulse" : undefined} />
                          {testing === id ? "Testing…" : "Test"}
                        </Button>
                        <Button
                          size="icon-sm"
                          variant="ghost"
                          aria-label={`Remove provider ${id}`}
                          title="Remove provider"
                          onClick={() => a.removeProvider(id)}
                        >
                          <Trash2 />
                        </Button>
                      </div>
                    </div>
                    <div className="grid gap-4 sm:grid-cols-2">
                      <Field label="Display name">
                        <Input
                          value={p.name ?? ""}
                          onChange={(e) => a.setProvider(id, { name: e.target.value })}
                          placeholder={id}
                          aria-label={`${id} display name`}
                        />
                      </Field>
                      <Field label="API">
                        <OptionSelect
                          value={p.api}
                          onChange={(api) => a.setProvider(id, { api: api as ProviderApi })}
                          ariaLabel={`${id} API`}
                          options={PROVIDER_APIS}
                          className="w-full"
                        />
                      </Field>
                      <Field label="Base URL">
                        <Input
                          value={p.baseUrl}
                          onChange={(e) => a.setProvider(id, { baseUrl: e.target.value })}
                          placeholder="https://api.example.com/v1"
                          aria-label={`${id} base URL`}
                          className="font-mono"
                        />
                      </Field>
                      <Field label="API key ref">
                        <Input
                          value={p.apiKey ?? ""}
                          onChange={(e) => a.setProvider(id, { apiKey: e.target.value })}
                          placeholder="dotenv://~/.env#MY_API_KEY"
                          aria-label={`${id} API key reference`}
                          className="font-mono"
                        />
                      </Field>
                    </div>
                    {test && (
                      <div
                        className={
                          test.ok
                            ? "flex flex-wrap items-center gap-2 rounded-md border border-success-foreground/20 bg-success/70 px-3 py-2 text-xs text-success-foreground"
                            : "flex flex-wrap items-start gap-2 rounded-md border border-destructive/25 bg-destructive/10 px-3 py-2 text-xs text-destructive"
                        }
                      >
                        {test.ok ? (
                          <>
                            <span className="font-medium">Connected ({test.latencyMs} ms)</span>
                            {test.modelCount !== null && (
                              <span>· {test.modelCount} models</span>
                            )}
                            {test.sampleModels.length > 0 && (
                              <span className="truncate font-mono opacity-80">
                                ({test.sampleModels.join(", ")})
                              </span>
                            )}
                          </>
                        ) : (
                          <span className="break-words">
                            Failed: {test.error ?? "Unknown error"}
                          </span>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}

          <div className="space-y-2 border-t px-4 py-3">
            <div className="text-sm font-medium">Add provider</div>
            <div className="flex flex-wrap items-center gap-2">
              <SearchableCombobox
                value={a.newProvider}
                onChange={a.setNewProvider}
                options={providerComboboxOptions}
                placeholder="models.dev provider id or custom id"
                searchPlaceholder="Search models.dev or type custom id…"
                ariaLabel="New provider id"
                className="min-w-52 flex-1 sm:max-w-80"
              />
              <Button
                variant="outline"
                onClick={a.addProvider}
                disabled={
                  !a.newProvider.trim() || Boolean(a.draft.providers?.[a.newProvider.trim()])
                }
              >
                <Plus /> Add provider
              </Button>
            </div>
          </div>

          <div className="border-t px-4 py-2.5 text-xs text-muted-foreground">
            Pick a models.dev provider to fill its API, base URL and default key reference; any other
            id is added as a custom endpoint. Use{" "}
            <span className="font-mono">dotenv://~/.env#NAME</span>,{" "}
            <span className="font-mono">keychain://service/account</span> or{" "}
            <span className="font-mono">op://vault/item/field</span> for the API key. Literal keys
            are rejected; files that receive a resolved key are written with mode 0600 and their
            diffs are hidden.
          </div>
        </Card>
      </div>
    </div>
  );
}
