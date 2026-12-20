import type { ComponentProps } from "solid-js";
import { mergeProps, splitProps } from "solid-js";
import { cn } from "@/lib/utils";

const Table = (props: ComponentProps<"table">) => {
  const [local, others] = splitProps(props, ["class"]);
  return <table data-slot="table" class={cn("z-table", local.class)} {...others} />;
};

type TableHeaderProps = ComponentProps<"thead"> & { sticky?: boolean };

const TableHeader = (props: TableHeaderProps) => {
  const mergedProps = mergeProps({ sticky: false }, props);
  const [local, others] = splitProps(mergedProps, ["class", "sticky"]);
  return (
    <thead
      data-slot="table-header"
      class={cn(
        "z-table-header",
        local.sticky && "sticky top-0 z-10 bg-background/95 backdrop-blur",
        local.class,
      )}
      {...others}
    />
  );
};

const TableBody = (props: ComponentProps<"tbody">) => {
  const [local, others] = splitProps(props, ["class"]);
  return <tbody data-slot="table-body" class={cn("z-table-body", local.class)} {...others} />;
};

const TableRow = (props: ComponentProps<"tr">) => {
  const [local, others] = splitProps(props, ["class"]);
  return <tr data-slot="table-row" class={cn("z-table-row", local.class)} {...others} />;
};

const TableHead = (props: ComponentProps<"th">) => {
  const [local, others] = splitProps(props, ["class"]);
  return (
    <th
      data-slot="table-head"
      class={cn("z-table-head h-8 px-4 text-muted-foreground", local.class)}
      {...others}
    />
  );
};

const TableCell = (props: ComponentProps<"td">) => {
  const [local, others] = splitProps(props, ["class"]);
  return (
    <td data-slot="table-cell" class={cn("px-4 py-1.5 align-middle", local.class)} {...others} />
  );
};

export { Table, TableBody, TableCell, TableHead, TableHeader, TableRow };
