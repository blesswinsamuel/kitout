import { cn } from "@/lib/utils";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

export interface Option {
  value: string;
  label: string;
}

const EMPTY_SENTINEL = "__kitout_empty__";

export function OptionSelect({
  value,
  onChange,
  options,
  placeholder,
  ariaLabel,
  size = "default",
  className,
  disabled,
}: {
  value: string | null | undefined;
  onChange: (value: string) => void;
  options: Option[];
  placeholder?: string;
  ariaLabel: string;
  size?: "sm" | "default";
  className?: string;
  disabled?: boolean;
}) {
  const hasEmpty = options.some((o) => o.value === "");
  const encodedValue =
    value === "" && hasEmpty ? EMPTY_SENTINEL : value || null;
  const items = options.map((opt) => ({
    value: opt.value === "" ? EMPTY_SENTINEL : opt.value,
    label: opt.label,
  }));

  return (
    <Select
      items={items}
      value={encodedValue}
      onValueChange={(next) =>
        onChange(next == null || next === EMPTY_SENTINEL ? "" : next)
      }
      disabled={disabled}
    >
      <SelectTrigger
        aria-label={ariaLabel}
        size={size}
        className={cn("min-w-0 max-w-full", className)}
      >
        <SelectValue placeholder={placeholder} className="truncate" />
      </SelectTrigger>
      <SelectContent>
        {items.map((opt) => (
          <SelectItem key={opt.value} value={opt.value}>
            {opt.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
