import { useMemo, useState } from "react";
import { FileText, Search } from "lucide-react";
import { ActionBadge } from "@/components/action";
import { EmptyState, PageHeader } from "@/components/page";
import { Input } from "@/components/ui/input";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import type { Plan } from "@/lib/api";

export function FilesView({ plan }: { plan: Plan | undefined }) {
  const [query, setQuery] = useState("");

  const allItems = useMemo(
    () =>
      (plan?.items ?? []).filter(
        (i) => i.source || i.mode === "generated" || i.mode === "merge",
      ),
    [plan],
  );

  const sourceOf = (i: Plan["items"][number]) =>
    i.source ?? (i.mode === "merge" ? "merged" : "generated");

  const items = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return allItems;
    return allItems.filter(
      (i) =>
        i.target.toLowerCase().includes(q) ||
        sourceOf(i).toLowerCase().includes(q) ||
        (i.profile ?? "").toLowerCase().includes(q),
    );
  }, [allItems, query]);

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Files" subtitle={`${allItems.length} managed`}>
        {allItems.length > 0 && (
          <div className="relative w-44 sm:w-56">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Filter files…"
              aria-label="Filter files"
              className="h-8 pl-8 text-xs md:h-7"
            />
          </div>
        )}
      </PageHeader>

      {allItems.length === 0 ? (
        <EmptyState icon={<FileText />} title="No managed files yet">
          Add files to <span className="font-mono">kitout.yaml</span> to see them here.
        </EmptyState>
      ) : (
        <div className="flex-1 overflow-auto">
          <Table>
            <TableHeader className="sticky top-0 z-10 bg-background/95 backdrop-blur">
              <TableRow>
                <TableHead className="pl-4">Target</TableHead>
                <TableHead className="max-md:hidden">Source</TableHead>
                <TableHead className="max-md:hidden">Mode</TableHead>
                <TableHead className="max-md:hidden">Profile</TableHead>
                <TableHead className="pr-4 text-right">Status</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {items.map((i) => (
                <TableRow key={i.id}>
                  <TableCell className="whitespace-normal pl-4 font-mono text-xs">
                    <div className="break-all">{i.target}</div>
                    <div className="mt-0.5 font-sans text-[11px] text-muted-foreground md:hidden">
                      {[sourceOf(i), i.mode, i.profile].filter(Boolean).join(" · ")}
                    </div>
                  </TableCell>
                  <TableCell className="font-mono text-xs text-muted-foreground max-md:hidden">
                    {sourceOf(i)}
                  </TableCell>
                  <TableCell className="text-xs max-md:hidden">{i.mode}</TableCell>
                  <TableCell className="text-xs max-md:hidden">{i.profile}</TableCell>
                  <TableCell className="pr-4 text-right">
                    <ActionBadge action={i.action} />
                  </TableCell>
                </TableRow>
              ))}
              {items.length === 0 && (
                <TableRow>
                  <TableCell colSpan={5} className="py-8 text-center text-xs text-muted-foreground">
                    No files match “{query}”.
                  </TableCell>
                </TableRow>
              )}
            </TableBody>
          </Table>
        </div>
      )}
    </div>
  );
}
