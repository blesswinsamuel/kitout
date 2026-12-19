import { Show, type JSX } from "solid-js";
import { X } from "lucide-solid";
import { Button } from "./button";

export function Dialog(props: {
  open: boolean;
  title: string;
  onClose: () => void;
  children: JSX.Element;
}) {
  return (
    <Show when={props.open}>
      <div
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-3 sm:p-6"
        onClick={props.onClose}
      >
        <div
          role="dialog"
          aria-modal="true"
          aria-label={props.title}
          class="flex max-h-[80vh] w-full max-w-2xl flex-col overflow-hidden rounded-lg border bg-background shadow-lg"
          onClick={(e) => e.stopPropagation()}
        >
          <div class="flex items-center justify-between gap-4 border-b px-4 py-2">
            <h2 class="text-[13px] font-medium">{props.title}</h2>
            <Button variant="ghost" size="icon" aria-label="Close" onClick={props.onClose}>
              <X />
            </Button>
          </div>
          <div class="min-h-0 flex-1 overflow-auto">{props.children}</div>
        </div>
      </div>
    </Show>
  );
}
