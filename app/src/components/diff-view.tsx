import { For } from "solid-js";

export function DiffView(props: { diff: string }) {
  const lines = () => props.diff.replace(/\n$/, "").split("\n");
  return (
    <pre class="selectable overflow-auto rounded-md border bg-muted/40 py-1 font-mono text-[12px] leading-[18px]">
      <For each={lines()}>
        {(line) => {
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
              class="px-3 whitespace-pre"
              classList={{
                "bg-diff-add": kind === "add",
                "bg-diff-del": kind === "del",
                "bg-diff-hunk text-muted-foreground": kind === "hunk",
                "font-semibold text-muted-foreground": kind === "file",
              }}
            >
              {line || " "}
            </div>
          );
        }}
      </For>
    </pre>
  );
}
