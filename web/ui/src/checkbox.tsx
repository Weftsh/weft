"use client";

// A labelled checkbox: the UI SDK's, which submits `name=value` with its form while checked. A description stands under
// the label and describes the box, without being part of its name. The label ticks the box too, and is never lower than
// the 24 pixels a thumb needs.

import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";

import { useId, type ReactNode } from "react";

import { cx } from "./cx.ts";

export function CheckboxField({
  name,
  value,
  label,
  description,
  defaultChecked,
  onCheckedChange,
}: {
  name: string;
  value: string;
  label: string;
  description?: ReactNode;
  defaultChecked?: boolean;
  /** Told each time it is ticked or unticked. */
  onCheckedChange?: (checked: boolean) => void;
}) {
  const described = useId();
  const box = (
    <label className="inline-flex min-h-6 cursor-pointer items-center gap-2 text-sm">
      <Checkbox
        name={name}
        value={value}
        aria-describedby={description ? described : undefined}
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
  if (!description) return box;
  return (
    <div className="grid justify-items-start gap-1.5">
      {box}
      <p id={described} className="text-xs text-muted-foreground">
        {description}
      </p>
    </div>
  );
}
