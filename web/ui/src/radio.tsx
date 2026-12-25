"use client";

// A labelled group of radios: the UI SDK's, one tab stop with arrow keys between them, submitting `name=value`
// with its form. `onChange` hears a choice as it is made, for a setting saved at once (how a cloud is scaled): such a
// one takes `value`, which it follows, where `defaultValue` is only what a form starts from.

import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { useId } from "react";

import { cx } from "./cx.ts";

export interface RadioOption {
  readonly value: string;
  readonly label: string;
}

export function RadioField({
  name,
  label,
  options,
  value,
  defaultValue,
  onChange,
  disabled,
}: {
  name: string;
  label: string;
  options: readonly RadioOption[];
  value?: string;
  defaultValue?: string;
  onChange?: (value: string) => void;
  disabled?: boolean;
}) {
  const id = useId();
  return (
    <div className="grid gap-2">
      <span id={id} className="text-sm font-medium text-foreground">
        {label}
      </span>
      <RadioGroup
        name={name}
        aria-labelledby={id}
        {...(value === undefined ? { defaultValue: defaultValue ?? null } : { value })}
        onValueChange={(chosen) => chosen !== null && onChange?.(chosen)}
        disabled={disabled ?? false}
        className="flex flex-wrap gap-x-5 gap-y-2"
      >
        {options.map((option) => (
          <label key={option.value} className="inline-flex min-h-6 cursor-pointer items-center gap-2 text-sm">
            <Radio
              value={option.value}
              className={cx(
                "inline-flex size-4 shrink-0 items-center justify-center rounded-full border border-input bg-card",
                "data-checked:border-primary data-disabled:opacity-50",
                "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring",
              )}
            >
              <RadioIndicator aria-hidden="true" className="size-2 rounded-full bg-primary" />
            </Radio>
            {option.label}
          </label>
        ))}
      </RadioGroup>
    </div>
  );
}
