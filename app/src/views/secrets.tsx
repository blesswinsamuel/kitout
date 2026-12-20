import { KeyRound, RefreshCcw, TriangleAlert } from "lucide-solid";
import { createResource, createSignal, For, Show } from "solid-js";
import { Field } from "../components/agents/shared";
import { Banner } from "../components/banner";
import { EmptyState, ErrorState, LoadingState, PageHeader } from "../components/page";
import { ToneBadge } from "../components/tone-badge";
import { Alert, AlertDescription } from "../components/ui/alert";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import { Card, CardDescription, CardHeader, CardTitle } from "../components/ui/card";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../components/ui/dialog";
import { Input } from "../components/ui/input";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "../components/ui/table";
import {
  api,
  errorMessage,
  type SecretRef,
  type SecretScheme,
  type SecretUseKind,
} from "../lib/api";

const backendLabels: Record<SecretScheme, string> = {
  dotenv: "dotenv",
  keychain: "keychain",
  op: "1Password",
};

const useKindLabels: Record<SecretUseKind, string> = {
  provider: "provider",
  mcp: "mcp",
  template: "template",
};

interface SecretsState {
  refs: SecretRef[] | null;
  error: string | null;
}

export function SecretsView() {
  const [state, { refetch }] = createResource(async (): Promise<SecretsState> => {
    try {
      return { refs: await api.secrets(), error: null };
    } catch (e) {
      return { refs: null, error: errorMessage(e) };
    }
  });
  const refs = () => state()?.refs ?? [];
  const loading = () => state.loading;
  const unresolved = () => refs().filter((secret) => !secret.resolved).length;

  const [target, setTarget] = createSignal<SecretRef | null>(null);
  const [value, setValue] = createSignal("");
  const [saving, setSaving] = createSignal(false);
  const [saveError, setSaveError] = createSignal<string | null>(null);
  const [notice, setNotice] = createSignal<string | null>(null);

  const subtitle = () => {
    const list = state()?.refs;
    if (!list) return undefined;
    if (list.length === 0) return "none";
    return `${list.length - unresolved()} of ${list.length} resolve`;
  };

  const openSet = (secret: SecretRef) => {
    setSaveError(null);
    setValue("");
    setTarget(secret);
  };

  const closeSet = () => {
    if (saving()) return;
    setTarget(null);
    setValue("");
    setSaveError(null);
  };

  const save = async () => {
    const secret = target();
    if (!secret || !value()) return;
    setSaving(true);
    setSaveError(null);
    try {
      await api.setSecret(secret.reference, value());
      setSaving(false);
      setTarget(null);
      setValue("");
      setNotice(`Stored ${secret.reference} in the OS keychain.`);
      await refetch();
    } catch (e) {
      setSaving(false);
      setSaveError(errorMessage(e));
    }
  };

  return (
    <div class="flex h-full flex-col">
      <PageHeader title="Secrets" subtitle={subtitle()}>
        <Button size="sm" variant="outline" onClick={() => void refetch()} disabled={loading()}>
          <RefreshCcw class={loading() ? "animate-spin" : ""} />
          Refresh
        </Button>
      </PageHeader>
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
      <Show when={state()?.error}>
        {(err) => (
          <ErrorState
            icon={<KeyRound />}
            title="Could not read secrets"
            message={err()}
            action={
              <Button variant="outline" onClick={() => void refetch()}>
                Try again
              </Button>
            }
          />
        )}
      </Show>
      <Show when={!state() && loading()}>
        <LoadingState label="Checking secret references…" />
      </Show>
      <Show when={state()?.refs}>
        {(list) => (
          <Show
            when={list().length > 0}
            fallback={
              <EmptyState icon={<KeyRound />} title="No secret references">
                Providers, MCP servers and templates can reference secrets with dotenv://,
                keychain:// or op://. References this host uses show up here with whether they
                resolve.
              </EmptyState>
            }
          >
            <div class="flex-1 overflow-auto">
              <div class="mx-auto w-full max-w-5xl space-y-4 p-4 sm:p-5">
                <Card class="gap-0">
                  <CardHeader class="border-b">
                    <CardTitle>Secret references</CardTitle>
                    <CardDescription>
                      Used by this host's providers, MCP servers and templates. Values resolve
                      only during plan and apply, and are never shown here.
                    </CardDescription>
                  </CardHeader>
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>Reference</TableHead>
                        <TableHead>Backend</TableHead>
                        <TableHead>Used by</TableHead>
                        <TableHead>Status</TableHead>
                        <TableHead class="w-0" />
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      <For each={list()}>
                        {(secret) => (
                          <TableRow>
                            <TableCell class="align-top">
                              <div class="selectable font-mono text-xs break-all">
                                {secret.reference}
                              </div>
                              <Show when={secret.error}>
                                {(error) => (
                                  <div class="mt-1 max-w-md text-xs break-words text-destructive selectable">
                                    {error()}
                                  </div>
                                )}
                              </Show>
                            </TableCell>
                            <TableCell class="align-top">
                              <Show
                                when={secret.backend}
                                fallback={
                                  <span class="text-xs text-muted-foreground">unknown</span>
                                }
                              >
                                {(backend) => (
                                  <Badge variant="outline">{backendLabels[backend()]}</Badge>
                                )}
                              </Show>
                            </TableCell>
                            <TableCell class="align-top">
                              <ul class="space-y-0.5 text-xs">
                                <For each={secret.uses}>
                                  {(entry) => (
                                    <li>
                                      <span class="text-muted-foreground">
                                        {useKindLabels[entry.kind]}
                                      </span>{" "}
                                      <span class="font-medium">{entry.name}</span>
                                      <Show when={entry.field}>
                                        {(field) => (
                                          <span class="text-muted-foreground"> · {field()}</span>
                                        )}
                                      </Show>
                                    </li>
                                  )}
                                </For>
                              </ul>
                            </TableCell>
                            <TableCell class="align-top">
                              <Show
                                when={secret.resolved}
                                fallback={<ToneBadge tone="danger">unresolved</ToneBadge>}
                              >
                                <ToneBadge tone="success">resolves</ToneBadge>
                              </Show>
                            </TableCell>
                            <TableCell class="align-top text-right">
                              <Show when={secret.backend === "keychain"}>
                                <Button
                                  size="sm"
                                  variant="outline"
                                  onClick={() => openSet(secret)}
                                >
                                  {secret.resolved ? "Update" : "Set value"}
                                </Button>
                              </Show>
                            </TableCell>
                          </TableRow>
                        )}
                      </For>
                    </TableBody>
                  </Table>
                </Card>
                <Show when={unresolved() > 0}>
                  <Alert>
                    <TriangleAlert />
                    <AlertDescription>
                      {unresolved() === 1
                        ? "1 reference does not resolve."
                        : `${unresolved()} references do not resolve.`}{" "}
                      Files using an unresolved reference stay untouched at apply time. Store
                      keychain values here, or add the missing dotenv keys or 1Password items at
                      their source.
                    </AlertDescription>
                  </Alert>
                </Show>
              </div>
            </div>
          </Show>
        )}
      </Show>
      <Dialog
        open={target() !== null}
        onOpenChange={(open) => {
          if (!open) closeSet();
        }}
      >
        <DialogContent class="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Store in keychain</DialogTitle>
            <DialogDescription>
              Saves the value in the OS keychain. kitout never writes it to the repo or state.
            </DialogDescription>
          </DialogHeader>
          <Show when={target()}>
            {(secret) => (
              <div class="space-y-3">
                <div class="rounded-md border bg-muted/40 px-3 py-2 font-mono text-xs break-all">
                  {secret().reference}
                </div>
                <Field label="Value" hint="Used in place of the reference during plan and apply.">
                  <Input
                    type="password"
                    value={value()}
                    onInput={(e) => setValue(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && value() && !saving()) void save();
                    }}
                    placeholder="Paste the secret value"
                    aria-label="Secret value"
                    autocomplete="off"
                  />
                </Field>
                <Show when={saveError()}>
                  {(message) => (
                    <Alert variant="destructive">
                      <TriangleAlert />
                      <AlertDescription class="selectable">{message()}</AlertDescription>
                    </Alert>
                  )}
                </Show>
              </div>
            )}
          </Show>
          <DialogFooter>
            <Button size="sm" variant="outline" onClick={closeSet} disabled={saving()}>
              Cancel
            </Button>
            <Button size="sm" onClick={() => void save()} disabled={!value() || saving()}>
              {saving() ? "Saving…" : "Save"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
