import { useState } from "react";
import { Check, ChevronsUpDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";

export interface ComboboxOption {
  value: string;
  label: string;
  hint?: string;
}

/**
 * Searchable combobox built from official shadcn Popover + Command.
 * Supports picking a catalog option OR committing any custom typed value.
 */
export function SearchableCombobox({
  value,
  onChange,
  options,
  placeholder,
  searchPlaceholder = "Search or type custom…",
  ariaLabel,
  title,
  className,
}: {
  value: string;
  onChange: (value: string) => void;
  options: ComboboxOption[];
  placeholder?: string;
  searchPlaceholder?: string;
  ariaLabel: string;
  title?: string;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");

  const trimmed = query.trim();
  const hasExact = options.some((o) => o.value === trimmed);

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (!next) setQuery("");
      }}
    >
      <PopoverTrigger
        render={
          <Button
            type="button"
            variant="outline"
            role="combobox"
            aria-expanded={open}
            aria-label={ariaLabel}
            title={title}
            className={cn(
              "justify-between font-normal",
              value ? "font-mono" : "text-muted-foreground",
              className,
            )}
          />
        }
      >
        <span className="truncate">{value || placeholder || "Select…"}</span>
        <ChevronsUpDown className="opacity-50" />
      </PopoverTrigger>
      <PopoverContent className="w-(--anchor-width) min-w-64 p-0" align="start">
        <Command shouldFilter={true}>
          <CommandInput
            placeholder={searchPlaceholder}
            value={query}
            onValueChange={setQuery}
          />
          <CommandList>
            <CommandEmpty>
              {trimmed ? (
                <button
                  type="button"
                  className="text-primary hover:underline"
                  onClick={() => {
                    onChange(trimmed);
                    setOpen(false);
                    setQuery("");
                  }}
                >
                  Use “{trimmed}”
                </button>
              ) : (
                "No options found."
              )}
            </CommandEmpty>
            {trimmed && !hasExact && (
              <CommandGroup heading="Custom">
                <CommandItem
                  value={`__custom__ ${trimmed}`}
                  onSelect={() => {
                    onChange(trimmed);
                    setOpen(false);
                    setQuery("");
                  }}
                  className="font-mono"
                >
                  Use “{trimmed}”
                </CommandItem>
              </CommandGroup>
            )}
            {options.length > 0 && (
              <CommandGroup>
                {options.map((opt) => (
                  <CommandItem
                    key={opt.value}
                    value={`${opt.label} ${opt.value}`}
                    onSelect={() => {
                      onChange(opt.value);
                      setOpen(false);
                      setQuery("");
                    }}
                  >
                    <Check
                      className={cn(
                        value === opt.value ? "opacity-100" : "opacity-0",
                      )}
                    />
                    <span className="truncate">{opt.label}</span>
                    {opt.hint && opt.hint !== opt.label && (
                      <span className="ml-auto truncate font-mono text-xs text-muted-foreground">
                        {opt.hint}
                      </span>
                    )}
                  </CommandItem>
                ))}
              </CommandGroup>
            )}
            {value && (
              <CommandGroup>
                <CommandItem
                  value="__clear__"
                  onSelect={() => {
                    onChange("");
                    setOpen(false);
                    setQuery("");
                  }}
                  className="text-muted-foreground"
                >
                  Clear value
                </CommandItem>
              </CommandGroup>
            )}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
