import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { KeyRound, RefreshCcw, TriangleAlert } from "lucide-react";
import { toast } from "sonner";
import { EmptyState, ErrorState, LoadingState, PageHeader } from "@/components/page";
import { ToneBadge } from "@/components/tone-badge";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  api,
  errorMessage,
  type SecretRef,
  type SecretScheme,
  type SecretUseKind,
} from "@/lib/api";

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

export function SecretsView() {
  const secretsQuery = useQuery({
    queryKey: ["secrets"],
    queryFn: () => api.secrets(),
  });

  const refs = secretsQuery.data ?? [];
  const unresolved = refs.filter((s) => !s.resolved).length;

  const [target, setTarget] = useState<SecretRef | null>(null);
  const [value, setValue] = useState("");
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);

  const subtitle = secretsQuery.data
    ? refs.length === 0
      ? "none"
      : `${refs.length - unresolved} of ${refs.length} resolve`
    : undefined;

  const openSet = (secret: SecretRef) => {
    setSaveError(null);
    setValue("");
    setTarget(secret);
  };

  const closeSet = () => {
    if (saving) return;
    setTarget(null);
    setValue("");
    setSaveError(null);
  };

  const save = async () => {
    if (!target || !value) return;
    setSaving(true);
    setSaveError(null);
    try {
      await api.setSecret(target.reference, value);
      toast.success(`Stored ${target.reference} in the OS keychain.`);
      setTarget(null);
      setValue("");
      await secretsQuery.refetch();
    } catch (e) {
      setSaveError(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Secrets" subtitle={subtitle}>
        <Button
          size="sm"
          variant="outline"
          onClick={() => void secretsQuery.refetch()}
          disabled={secretsQuery.isFetching}
        >
          <RefreshCcw className={secretsQuery.isFetching ? "size-3.5 animate-spin" : "size-3.5"} />
          <span className="max-sm:hidden">Refresh</span>
        </Button>
      </PageHeader>

      {secretsQuery.isError ? (
        <ErrorState
          icon={<KeyRound />}
          title="Could not read secrets"
          message={errorMessage(secretsQuery.error)}
          action={
            <Button variant="outline" onClick={() => void secretsQuery.refetch()}>
              Try again
            </Button>
          }
        />
      ) : secretsQuery.isLoading ? (
        <LoadingState label="Checking secret references…" />
      ) : refs.length === 0 ? (
        <EmptyState icon={<KeyRound />} title="No secret references">
          Providers, MCP servers and templates can reference secrets with dotenv://, keychain:// or
          op://. References this host uses show up here with whether they resolve.
        </EmptyState>
      ) : (
        <div className="flex-1 overflow-auto">
          <div className="mx-auto w-full max-w-5xl space-y-4 p-4 sm:p-5">
            <Card className="gap-0 py-0">
              <CardHeader className="gap-1 border-b px-4 py-3 [.border-b]:pb-3">
                <CardTitle className="text-sm">Secret references</CardTitle>
                <CardDescription className="text-xs">
                  Used by this host&apos;s providers, MCP servers and templates. Values resolve only
                  during plan and apply, and are never shown here.
                </CardDescription>
              </CardHeader>
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead className="pl-4">Reference</TableHead>
                    <TableHead className="max-md:hidden">Backend</TableHead>
                    <TableHead className="max-sm:hidden">Used by</TableHead>
                    <TableHead className="text-right">Status</TableHead>
                    <TableHead className="w-0 pr-4" />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {refs.map((secret) => (
                    <TableRow key={secret.reference}>
                      <TableCell className="pl-4 align-top whitespace-normal">
                        <div className="font-mono text-xs break-all">{secret.reference}</div>
                        {secret.error && (
                          <div className="mt-1 max-w-md text-xs break-words text-destructive">
                            {secret.error}
                          </div>
                        )}
                        <div className="mt-1 flex flex-wrap gap-1 text-[11px] text-muted-foreground sm:hidden">
                          {secret.backend && (
                            <Badge variant="outline" className="text-[10px]">
                              {backendLabels[secret.backend]}
                            </Badge>
                          )}
                          {secret.uses.map((u, i) => (
                            <span key={i}>
                              {useKindLabels[u.kind]} {u.name}
                            </span>
                          ))}
                        </div>
                      </TableCell>
                      <TableCell className="align-top max-md:hidden">
                        {secret.backend ? (
                          <Badge variant="outline" className="text-[11px]">
                            {backendLabels[secret.backend]}
                          </Badge>
                        ) : (
                          <span className="text-xs text-muted-foreground">unknown</span>
                        )}
                      </TableCell>
                      <TableCell className="align-top max-sm:hidden">
                        <ul className="space-y-0.5 text-xs">
                          {secret.uses.map((entry, idx) => (
                            <li key={idx}>
                              <span className="text-muted-foreground">
                                {useKindLabels[entry.kind]}
                              </span>{" "}
                              <span className="font-medium">{entry.name}</span>
                              {entry.field && (
                                <span className="text-muted-foreground"> · {entry.field}</span>
                              )}
                            </li>
                          ))}
                        </ul>
                      </TableCell>
                      <TableCell className="align-top text-right">
                        {secret.resolved ? (
                          <ToneBadge tone="success">resolves</ToneBadge>
                        ) : (
                          <ToneBadge tone="danger">unresolved</ToneBadge>
                        )}
                      </TableCell>
                      <TableCell className="pr-4 align-top text-right">
                        {secret.backend === "keychain" && (
                          <Button
                            size="sm"
                            variant="outline"
                            className="h-7 px-2 text-xs"
                            onClick={() => openSet(secret)}
                          >
                            {secret.resolved ? "Update" : "Set value"}
                          </Button>
                        )}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </Card>

            {unresolved > 0 && (
              <Alert>
                <TriangleAlert className="size-4" />
                <AlertDescription className="text-xs">
                  {unresolved === 1
                    ? "1 reference does not resolve."
                    : `${unresolved} references do not resolve.`}{" "}
                  Files using an unresolved reference stay untouched at apply time. Store keychain
                  values here, or add the missing dotenv keys or 1Password items at their source.
                </AlertDescription>
              </Alert>
            )}
          </div>
        </div>
      )}

      <Dialog open={target !== null} onOpenChange={(open) => !open && closeSet()}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Store in keychain</DialogTitle>
            <DialogDescription>
              Saves the value in the OS keychain. kitout never writes it to the repo or state.
            </DialogDescription>
          </DialogHeader>
          {target && (
            <div className="space-y-3">
              <div className="rounded-md border bg-muted/40 px-3 py-2 font-mono text-xs break-all">
                {target.reference}
              </div>
              <div className="space-y-1.5">
                <Label htmlFor="secret-value" className="text-xs text-muted-foreground">
                  Value
                </Label>
                <Input
                  id="secret-value"
                  type="password"
                  value={value}
                  onChange={(e) => setValue(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && value && !saving) void save();
                  }}
                  placeholder="Paste the secret value"
                  autoComplete="off"
                />
                <p className="text-[11px] text-muted-foreground">
                  Used in place of the reference during plan and apply.
                </p>
              </div>
              {saveError && (
                <Alert variant="destructive">
                  <TriangleAlert className="size-4" />
                  <AlertDescription>{saveError}</AlertDescription>
                </Alert>
              )}
            </div>
          )}
          <DialogFooter>
            <Button size="sm" variant="outline" onClick={closeSet} disabled={saving}>
              Cancel
            </Button>
            <Button size="sm" onClick={() => void save()} disabled={!value || saving}>
              {saving ? "Saving…" : "Save"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
