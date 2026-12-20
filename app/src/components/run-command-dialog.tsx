import { cn } from "../lib/utils";
import { Button } from "./ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "./ui/dialog";

export function CommandBlock(props: { command: string; class?: string }) {
  return (
    <p
      class={cn(
        "selectable rounded-md bg-muted/40 px-2.5 py-1.5 font-mono text-[11px] break-words text-muted-foreground",
        props.class,
      )}
    >
      {props.command}
    </p>
  );
}

/** Confirms a command before running it: Cancel or Run. */
export function RunCommandDialog(props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description?: string;
  command: string;
  confirmLabel?: string;
  destructive?: boolean;
  onConfirm: () => void;
}) {
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange}>
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{props.title}</DialogTitle>
          <DialogDescription>{props.description}</DialogDescription>
        </DialogHeader>
        <CommandBlock command={props.command} />
        <DialogFooter>
          <Button size="sm" variant="outline" onClick={() => props.onOpenChange(false)}>
            Cancel
          </Button>
          <Button
            size="sm"
            variant={props.destructive ? "destructive" : "default"}
            onClick={props.onConfirm}
          >
            {props.confirmLabel ?? "Run"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
