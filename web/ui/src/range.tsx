"use client";

// A labelled range control: the native slider with the dashboard's look, so pages never use a raw
// `<input type="range">` (held by xtask web rules). The thumb stays visible; focus-visible rings
// the control (keyboard), never opacity-0 overlays that hide the real thumb.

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

/**
 * Track + thumb styles for the native range. Thumb is always painted (accent fill, card border);
 * focus-visible draws a ring on the input itself.
 */
const rangeClass = cx(
  "w-full h-8 cursor-pointer appearance-none bg-transparent",
  "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring",
  // Transparent native track — pages may paint a filled progress behind the input; the thumb stays visible.
  "[&::-webkit-slider-runnable-track]:h-1.5 [&::-webkit-slider-runnable-track]:rounded-full [&::-webkit-slider-runnable-track]:bg-transparent",
  // WebKit thumb — visible, vertically centered on the h-8 hit target (never opacity-0)
  "[&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:size-4 [&::-webkit-slider-thumb]:-mt-[5px]",
  "[&::-webkit-slider-thumb]:rounded-full [&::-webkit-slider-thumb]:border-2 [&::-webkit-slider-thumb]:border-card",
  "[&::-webkit-slider-thumb]:bg-accent [&::-webkit-slider-thumb]:shadow-sm",
  // Firefox track + thumb
  "[&::-moz-range-track]:h-1.5 [&::-moz-range-track]:rounded-full [&::-moz-range-track]:bg-transparent",
  "[&::-moz-range-thumb]:size-4 [&::-moz-range-thumb]:rounded-full [&::-moz-range-thumb]:border-2",
  "[&::-moz-range-thumb]:border-card [&::-moz-range-thumb]:bg-accent [&::-moz-range-thumb]:shadow-sm",
);

/** A range (slider) field with a visible label, focus ring, and optional description. */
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
        className={cx(rangeClass, inputClassName)}
        onChange={(event) => onValueChange(Number(event.target.value))}
      />
      {description ? (
        <FieldDescription className="text-xs text-muted-foreground">{description}</FieldDescription>
      ) : null}
    </Field>
  );
}
