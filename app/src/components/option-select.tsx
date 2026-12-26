import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";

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
    value === "" && hasEmpty ? EMPTY_SENTINEL : value || undefined;

  return (
    <Select
      value={encodedValue}
      onValueChange={(next) => onChange(next === EMPTY_SENTINEL ? "" : next)}
      disabled={disabled}
    >
      <SelectTrigger
        aria-label={ariaLabel}
        size={size}
        className={cn("text-xs", size === "sm" ? "h-8 md:h-7" : "h-9 md:h-8", className)}
      >
        <SelectValue placeholder={placeholder} />
      </SelectTrigger>
      <SelectContent>
        {options.map((opt) => (
          <SelectItem
            key={opt.value || EMPTY_SENTINEL}
            value={opt.value === "" ? EMPTY_SENTINEL : opt.value}
            className="text-xs"
          >
            {opt.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
