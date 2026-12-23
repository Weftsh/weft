"use client";

// A labelled checkbox: the UI SDK's, which submits `name=value` with its form while checked.

import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";

import { cx } from "./cx.ts";

export function CheckboxField({
  name,
  value,
  label,
  defaultChecked,
  onCheckedChange,
}: {
  name: string;
  value: string;
  label: string;
  defaultChecked?: boolean;
  /** Told each time it is ticked or unticked. */
  onCheckedChange?: (checked: boolean) => void;
}) {
  return (
    <label className="inline-flex cursor-pointer items-center gap-2 text-sm">
      <Checkbox
        name={name}
        value={value}
        defaultChecked={defaultChecked ?? false}
        onCheckedChange={(checked) => onCheckedChange?.(checked === true)}
        className={cx(
          "inline-flex size-4 shrink-0 items-center justify-center rounded-[4px] border border-input bg-card",
          "data-checked:border-primary data-checked:bg-primary",
          "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring",
        )}
      >
        <CheckboxIndicator aria-hidden="true" className="text-[11px] leading-none text-primary-foreground">
          ✓
        </CheckboxIndicator>
      </Checkbox>
      {label}
    </label>
  );
}
