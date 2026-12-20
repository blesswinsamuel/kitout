import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "./ui/select";

export interface SelectOption {
  value: string;
  label: string;
}

/** A compact single-value select over string options, backed by Zaidan's Select. */
export function OptionSelect(props: {
  value: string | null;
  onChange: (value: string) => void;
  options: SelectOption[];
  placeholder?: string;
  ariaLabel?: string;
  title?: string;
  disabled?: boolean;
  size?: "sm" | "default";
  class?: string;
}) {
  return (
    <Select<SelectOption>
      options={props.options}
      optionValue={(o) => o.value}
      optionTextValue={(o) => o.label}
      value={props.options.find((o) => o.value === props.value) ?? null}
      onChange={(o) => {
        if (o) props.onChange(o.value);
      }}
      itemComponent={(itemProps) => (
        <SelectItem item={itemProps.item}>{itemProps.item.rawValue.label}</SelectItem>
      )}
      placeholder={props.placeholder}
      disabled={props.disabled}
    >
      <SelectTrigger
        size={props.size}
        class={props.class}
        aria-label={props.ariaLabel}
        title={props.title}
      >
        <SelectValue<SelectOption>>
          {(state) => state.selectedOption().label}
        </SelectValue>
      </SelectTrigger>
      <SelectContent />
    </Select>
  );
}
