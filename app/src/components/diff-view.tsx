import { cn } from "@/lib/utils";

export function DiffView({ diff }: { diff: string }) {
  const lines = diff.replace(/\n$/, "").split("\n");
  return (
    <pre className="overflow-x-auto rounded-md border bg-card py-1.5 font-mono text-xs leading-5">
      {lines.map((line, index) => {
        const kind =
          line.startsWith("+++") || line.startsWith("---")
            ? "file"
            : line.startsWith("@@")
              ? "hunk"
              : line.startsWith("+")
                ? "add"
                : line.startsWith("-")
                  ? "del"
                  : "ctx";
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
  );
}
