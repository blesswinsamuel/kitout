import { Plus, RefreshCcw, Trash2, TriangleAlert } from "lucide-solid";
import { createSignal, For, Show } from "solid-js";
import { apiLabel, PROVIDER_APIS } from "../../lib/agents";
import type { CatalogProvider, ProviderApi } from "../../lib/api";
import { OptionSelect } from "../option-select";
import { ToneBadge } from "../tone-badge";
import { Alert, AlertDescription } from "../ui/alert";
import { Button } from "../ui/button";
import { Card, CardAction, CardDescription, CardHeader, CardTitle } from "../ui/card";
import {
  Combobox,
  ComboboxContent,
  ComboboxInput,
  ComboboxItem,
} from "../ui/combobox";
import { Input } from "../ui/input";
import { ComboboxValueSync, Field } from "./shared";
import { useAgents } from "./state";

export function ProvidersTab() {
  const a = useAgents();
  const [providerOpen, setProviderOpen] = createSignal(false);
  const selectedProvider = () =>
    a.addableProviders().find((provider) => provider.id === a.newProvider().trim());

  return (
    <div class="h-full overflow-y-auto p-4 sm:p-5">
      <div class="mx-auto max-w-4xl space-y-4">
        <Card class="gap-0">
          <CardHeader class="border-b">
            <CardTitle>Providers</CardTitle>
            <CardDescription>
              Endpoints harnesses can use. Keys are secret refs, resolved only at apply time.
            </CardDescription>
            <CardAction>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void a.loadCatalog(true)}
                disabled={a.catalogLoading()}
              >
                <RefreshCcw class={a.catalogLoading() ? "animate-spin" : ""} />
                Update catalog
              </Button>
            </CardAction>
          </CardHeader>
          <Show when={a.catalogError()}>
            <div class="border-b px-4 py-2">
              <Alert variant="destructive">
                <TriangleAlert />
                <AlertDescription class="selectable">
                  models.dev catalog unavailable: {a.catalogError()}
                </AlertDescription>
              </Alert>
            </div>
          </Show>
          <Show
            when={a.providerIds().length > 0}
            fallback={
              <div class="p-4 text-muted-foreground">
                No providers yet. Add one below; picking a models.dev provider fills its API, base
                URL and default key reference.
              </div>
            }
          >
            <div class="divide-y">
              <For each={a.providerIds()}>
                {(id) => {
                  const provider = () => a.draft().providers?.[id];
                  const entry = () => a.catalogById().get(id);
                  const usage = () => a.providerUsage(id);
                  return (
                    <Show when={provider()}>
                      {(p) => (
                        <div class="space-y-3 p-4">
                          <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
                            <span class="font-mono font-medium">{id}</span>
                            <span class="text-muted-foreground">
                              {apiLabel(p().api)}
                            </span>
                            <Show when={entry()}>
                              {(c) => (
                                <ToneBadge
                                  tone="neutral"
                                  title={`${c().models.length} models in models.dev`}
                                >
                                  {c().models.length} models
                                </ToneBadge>
                              )}
                            </Show>
                            <Show when={usage().length > 0}>
                              <span class="min-w-0 truncate text-muted-foreground">
                                Used by {usage().join(", ")}
                              </span>
                            </Show>
                            <Button
                              size="icon"
                              variant="ghost"
                              class="ml-auto"
                              aria-label={`Remove provider ${id}`}
                              title="Remove provider"
                              onClick={() => a.removeProvider(id)}
                            >
                              <Trash2 />
                            </Button>
                          </div>
                          <div class="grid gap-3 sm:grid-cols-2">
                            <Field label="Display name">
                              <Input
                                value={p().name ?? ""}
                                onInput={(e) =>
                                  a.setProvider(id, { name: e.currentTarget.value })
                                }
                                placeholder={id}
                                aria-label={`${id} display name`}
                              />
                            </Field>
                            <Field label="API">
                              <OptionSelect
                                value={p().api}
                                onChange={(api) =>
                                  a.setProvider(id, { api: api as ProviderApi })
                                }
                                ariaLabel={`${id} API`}
                                options={PROVIDER_APIS}
                                class="w-full"
                              />
                            </Field>
                            <Field label="Base URL">
                              <Input
                                value={p().baseUrl}
                                onInput={(e) =>
                                  a.setProvider(id, { baseUrl: e.currentTarget.value })
                                }
                                placeholder="https://api.example.com/v1"
                                aria-label={`${id} base URL`}
                                class="font-mono"
                              />
                            </Field>
                            <Field label="API key ref">
                              <Input
                                value={p().apiKey ?? ""}
                                onInput={(e) =>
                                  a.setProvider(id, { apiKey: e.currentTarget.value })
                                }
                                placeholder="dotenv://~/.env#MY_API_KEY"
                                aria-label={`${id} API key reference`}
                                class="font-mono"
                              />
                            </Field>
                          </div>
                        </div>
                      )}
                    </Show>
                  );
                }}
              </For>
            </div>
          </Show>
          <div class="space-y-1.5 border-t px-4 py-3">
            <div class="font-medium text-muted-foreground">Add provider</div>
            <div class="flex flex-wrap items-center gap-2">
              <Combobox<CatalogProvider>
                noResetInputOnBlur
                options={a.addableProviders()}
                optionValue={(provider) => provider.id}
                optionTextValue={(provider) => `${provider.name} ${provider.id}`}
                optionLabel={(provider) => provider.id}
                value={selectedProvider() ?? null}
                onChange={(provider) => {
                  if (provider) a.setNewProvider(provider.id);
                }}
                onInputChange={(value) => a.setNewProvider(value)}
                onOpenChange={(open) => setProviderOpen(open)}
                itemComponent={(itemProps) => (
                  <ComboboxItem item={itemProps.item}>
                    <span class="truncate">{itemProps.item.rawValue.name}</span>
                    <span class="font-mono text-xs text-muted-foreground">
                      {itemProps.item.rawValue.id}
                    </span>
                  </ComboboxItem>
                )}
              >
                <ComboboxValueSync value={a.newProvider()} />
                <ComboboxInput
                  placeholder="models.dev provider id or custom id"
                  aria-label="New provider id"
                  class="min-w-52 flex-1 font-mono sm:max-w-80"
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !providerOpen()) a.addProvider();
                  }}
                />
                <ComboboxContent />
              </Combobox>
              <Button
                size="sm"
                variant="outline"
                onClick={a.addProvider}
                disabled={
                  !a.newProvider().trim() || !!a.draft().providers?.[a.newProvider().trim()]
                }
              >
                <Plus /> Add provider
              </Button>
            </div>
          </div>
          <div class="border-t px-4 py-2 text-muted-foreground">
            Pick a models.dev provider to fill its API, base URL and default key reference; any
            other id is added as a custom endpoint. Use{" "}
            <span class="font-mono">dotenv://~/.env#NAME</span>,{" "}
            <span class="font-mono">keychain://service/account</span> or{" "}
            <span class="font-mono">op://vault/item/field</span> for the API key. Literal keys are
            rejected; files that receive a resolved key are written with mode 0600 and their diffs
            are hidden.
          </div>
        </Card>
      </div>
    </div>
  );
}
