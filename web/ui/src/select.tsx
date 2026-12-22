"use client";

// A labelled choice of one from a list: a native <select> inside the UI SDK's Field, so the label names it, the
// browser's own picker opens on a phone, and the browser's validation shows in this field's words. `placeholder`
// is a first option worth nothing, so a required field is never filled in for the person.

import { Field, FieldControl, FieldError, FieldLabel } from "@ui-sdk/react/field";

import { dressed } from "./cx.ts";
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
  /** The option chosen at first, when the field is not controlled. */
  defaultValue?: string;
  /** The option chosen, when the field is controlled. */
  value?: string;
  onChange?: (value: string) => void;
  disabled?: boolean;
  /** What else describes the field, by id. */
  describedBy?: string;
}

export function SelectField({
  name,
  label,
  options,
  placeholder,
  required,
  hint,
  className,
  defaultValue,
  value,
  onChange,
  disabled,
  describedBy,
}: SelectFieldProps) {
  return (
    <Field name={name} className={dressed("own:grid own:min-w-0 own:content-start own:gap-1.5", className)}>
      <FieldLabel className="text-sm font-medium text-foreground">{label}</FieldLabel>
      <FieldControl
        render={<select />}
        required={required}
        {...(value === undefined ? { defaultValue: defaultValue ?? "" } : { value })}
        onChange={onChange ? (event: { target: { value: string } }) => onChange(event.target.value) : undefined}
        disabled={disabled}
        aria-describedby={describedBy}
        className={inputClass}
      >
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
