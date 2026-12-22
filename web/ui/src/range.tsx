"use client";

// A labelled range control: the native slider with the dashboard's look, so pages never use a raw
// `<input type="range">` (held by xtask web rules).

import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import type { ReactNode } from "react";

import { cx } from "./cx.ts";

export interface RangeFieldProps {
  name: string;
  label: string;
  description?: ReactNode;
  value: number;
  onValueChange: (value: number) => void;
  min: number;
  max: number;
  step?: number;
  /** Spoken value for assistive tech when the numeric value is not enough. */
  valueText?: string;
  className?: string;
  inputClassName?: string;
}

/** A range (slider) field with a visible label and optional description. */
export function RangeField({
  name,
  label,
  description,
  value,
  onValueChange,
  min,
  max,
  step = 1,
  valueText,
  className,
  inputClassName,
}: RangeFieldProps) {
  return (
    <Field name={name} className={cx("grid min-w-0 content-start gap-1.5", className)}>
      <FieldLabel className="text-sm font-medium text-foreground">{label}</FieldLabel>
      <input
        type="range"
        name={name}
        min={min}
        max={max}
        step={step}
        value={value}
        aria-valuetext={valueText}
        className={cx("w-full accent-[var(--accent)]", inputClassName)}
        onChange={(event) => onValueChange(Number(event.target.value))}
      />
      {description ? (
        <FieldDescription className="text-xs text-muted-foreground">{description}</FieldDescription>
      ) : null}
    </Field>
  );
}
