"use client";

// A labelled choice of one from a list: a native <select> inside the UI SDK's Field, so the label names it, the
// browser's own picker opens on a phone, and the browser's validation shows in this field's words. `placeholder`
// is a first option worth nothing, so a required field is never filled in for the person.

import { Field, FieldControl, FieldError, FieldLabel } from "@ui-sdk/react/field";

import { cx } from "./cx.ts";
import { inputClass } from "./field.tsx";

export interface SelectOption {
  readonly value: string;
  readonly label: string;
}

export interface SelectFieldProps {
  name: string;
  label: string;
  options: readonly SelectOption[];
  placeholder?: string;
  required?: boolean;
  /** What the browser says when `required` is not met, in this field's words. */
  hint?: string;
  className?: string;
}

export function SelectField({ name, label, options, placeholder, required, hint, className }: SelectFieldProps) {
  return (
    <Field name={name} className={cx("grid min-w-0 content-start gap-1.5", className)}>
      <FieldLabel className="text-sm font-medium text-foreground">{label}</FieldLabel>
      <FieldControl render={<select />} required={required} defaultValue="" className={inputClass}>
        {placeholder !== undefined ? (
          <option value="" disabled>
            {placeholder}
          </option>
        ) : null}
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </FieldControl>
      <FieldError className="text-sm text-danger">{hint}</FieldError>
    </Field>
  );
}
