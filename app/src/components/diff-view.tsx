import { useMemo, useState } from "react";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";

type LineKind = "file" | "hunk" | "add" | "del" | "ctx";

interface SplitRow {
  kind: "hunk" | "pair";
  left?: { text: string; kind: "del" | "ctx" };
  right?: { text: string; kind: "add" | "ctx" };
  hunk?: string;
}

function classify(line: string): LineKind {
  if (line.startsWith("+++") || line.startsWith("---")) return "file";
  if (line.startsWith("@@")) return "hunk";
  if (line.startsWith("+")) return "add";
  if (line.startsWith("-")) return "del";
  return "ctx";
}

function toSplitRows(lines: string[]): SplitRow[] {
  const rows: SplitRow[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    const kind = classify(line);
    if (kind === "file") {
      i += 1;
      continue;
    }
    if (kind === "hunk") {
      rows.push({ kind: "hunk", hunk: line });
      i += 1;
      continue;
    }
    if (kind === "ctx") {
      const text = line.startsWith(" ") ? line.slice(1) : line;
      rows.push({ kind: "pair", left: { text, kind: "ctx" }, right: { text, kind: "ctx" } });
      i += 1;
      continue;
    }
    const dels: string[] = [];
    while (i < lines.length && classify(lines[i]) === "del") {
      dels.push(lines[i].slice(1));
      i += 1;
    }
    const adds: string[] = [];
    while (i < lines.length && classify(lines[i]) === "add") {
      adds.push(lines[i].slice(1));
      i += 1;
    }
    const count = Math.max(dels.length, adds.length);
    for (let j = 0; j < count; j += 1) {
      rows.push({
        kind: "pair",
        left: j < dels.length ? { text: dels[j], kind: "del" } : undefined,
        right: j < adds.length ? { text: adds[j], kind: "add" } : undefined,
      });
    }
  }
  return rows;
}

export function DiffView({ diff }: { diff: string }) {
  const [mode, setMode] = useState<"unified" | "split">("unified");
  const lines = useMemo(() => diff.replace(/\n$/, "").split("\n"), [diff]);
  const splitRows = useMemo(
    () => (mode === "split" ? toSplitRows(lines) : []),
    [lines, mode],
  );

  return (
    <div className="space-y-2">
      <div className="hidden justify-end md:flex">
        <Tabs value={mode} onValueChange={(v) => setMode(v as "unified" | "split")}>
          <TabsList>
            <TabsTrigger value="unified">Unified</TabsTrigger>
            <TabsTrigger value="split">Split</TabsTrigger>
          </TabsList>
        </Tabs>
      </div>

      {/* Unified view (always shown on mobile, selectable on desktop) */}
      <pre
        className={cn(
          "overflow-x-auto rounded-lg bg-card py-1.5 font-mono text-xs leading-5 ring-1 ring-foreground/10",
          mode === "split" && "md:hidden",
        )}
      >
        {lines.map((line, index) => {
          const kind = classify(line);
          return (
            <div
              key={index}
              className={cn(
                "px-3 whitespace-pre",
                kind === "add" && "bg-diff-add",
                kind === "del" && "bg-diff-del",
                kind === "hunk" && "bg-diff-hunk text-muted-foreground",
                kind === "file" && "font-semibold text-muted-foreground",
              )}
            >
              {line || " "}
            </div>
          );
        })}
      </pre>

      {/* Split view (desktop only) */}
      {mode === "split" && (
        <div className="hidden overflow-x-auto rounded-lg bg-card font-mono text-xs leading-5 ring-1 ring-foreground/10 md:block">
          <div className="min-w-[640px] py-1">
            {splitRows.map((row, index) =>
              row.kind === "hunk" ? (
                <div
                  key={index}
                  className="bg-diff-hunk px-3 text-muted-foreground whitespace-pre"
                >
                  {row.hunk}
                </div>
              ) : (
                <div key={index} className="grid grid-cols-2 divide-x">
                  <div
                    className={cn(
                      "min-w-0 px-3 whitespace-pre-wrap break-all",
                      row.left?.kind === "del" && "bg-diff-del",
                      !row.left && "bg-muted/30",
                    )}
                  >
                    {row.left ? row.left.text || " " : " "}
                  </div>
                  <div
                    className={cn(
                      "min-w-0 px-3 whitespace-pre-wrap break-all",
                      row.right?.kind === "add" && "bg-diff-add",
                      !row.right && "bg-muted/30",
                    )}
                  >
                    {row.right ? row.right.text || " " : " "}
                  </div>
                </div>
              ),
            )}
          </div>
        </div>
      )}
    </div>
  );
}
