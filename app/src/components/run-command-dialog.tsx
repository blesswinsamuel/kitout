import { Button } from "@/components/ui/button";
import { ResponsiveDialog } from "@/components/responsive-dialog";
import { cn } from "@/lib/utils";

export function CommandBlock({
  command,
  className,
}: {
  command: string;
  className?: string;
}) {
  return (
    <p
      className={cn(
        "rounded-md border bg-muted/50 px-2.5 py-2 font-mono text-xs break-words text-foreground",
        className,
      )}
    >
      {command}
    </p>
  );
}

/** Confirms a command before running it: Cancel or Run. */
export function RunCommandDialog({
  open,
  onOpenChange,
  title,
  description,
  command,
  confirmLabel,
  destructive,
  onConfirm,
}: {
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
    <ResponsiveDialog
      open={open}
      onOpenChange={onOpenChange}
      title={title}
      description={description}
      className="sm:max-w-md"
      footer={
        <>
          <Button size="sm" variant="outline" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button
            size="sm"
            variant={destructive ? "destructive" : "default"}
            onClick={onConfirm}
          >
            {confirmLabel ?? "Run"}
          </Button>
        </>
      }
    >
      <CommandBlock command={command} />
    </ResponsiveDialog>
  );
}
