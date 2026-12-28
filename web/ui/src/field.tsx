"use client";

// A labelled text field: the UI SDK's Field and Input, so the label names the control, the description and any
// error describe it, and the browser's own validation shows in words. `error` is what the API said about the
// value (shown at once, cleared as the person types). `secret` marks a value a browser agent must not read back
// (`data-agent-secret`, decision 0042).

import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { useId, type ReactNode } from "react";

import { cx, dressed } from "./cx.ts";

export interface TextFieldProps {
  name: string;
  label: string;
  description?: ReactNode;
  error?: string | undefined;
  onEdit?: () => void;
  /** Controlled value; with `onValueChange`, the field is driven by the parent. */
  value?: string;
  onValueChange?: (value: string) => void;
  required?: boolean;
  defaultValue?: string;
  placeholder?: string;
  autoComplete?: string;
  spellCheck?: boolean;
  inputMode?: "text" | "numeric" | "email";
  pattern?: string;
  /** The id of a `<datalist>` whose options the browser offers as the person types. */
  list?: string;
  /** What the browser says when `pattern` or `required` is not met, in this field's words. */
  hint?: string;
  secret?: boolean;
  /** What its number counts, shown after it and read out with it: "MB". */
  unit?: string;
  className?: string;
  /** Id of a listbox this field autocompletes against. */
  "aria-controls"?: string;
  "aria-autocomplete"?: "list" | "none";
  /** Id of words that say more of this field and stand elsewhere, as one hint under two fields does. */
  "aria-describedby"?: string;
}

export const inputClass = cx(
  "h-10 w-full min-w-0 rounded-md border border-input bg-card px-3 text-sm text-foreground",
  "placeholder:text-muted-foreground focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring",
  "data-invalid:border-danger disabled:opacity-50",
);

export function TextField(props: TextFieldProps) {
  const { name, label, description, error, onEdit, onValueChange, secret, hint, unit, className, ...input } = props;
  const unitId = useId();
  const control = (
    <Input
      {...input}
      {...(secret ? { "data-agent-secret": "", type: "password", autoComplete: "off" } : {})}
      {...(unit ? { "aria-describedby": cx(unitId, input["aria-describedby"]) } : {})}
      className={cx(inputClass, unit && "pr-11")}
      onValueChange={(value) => {
        onValueChange?.(value);
        onEdit?.();
      }}
    />
  );
  return (
    <Field
      name={name}
      invalid={error ? true : undefined}
      className={dressed("own:grid own:min-w-0 own:content-start own:gap-1.5", className)}
    >
      <FieldLabel className="text-sm font-medium text-foreground">{label}</FieldLabel>
      {unit ? (
        <div className="relative">
          {control}
          <span
            id={unitId}
            className="pointer-events-none absolute inset-y-0 right-3 flex items-center text-sm text-muted-foreground"
          >
            {unit}
          </span>
        </div>
      ) : (
        control
      )}
      {description ? (
        <FieldDescription className="text-xs text-muted-foreground">{description}</FieldDescription>
      ) : null}
      {error ? (
        <FieldError match className="text-sm text-danger">
          {error}
        </FieldError>
      ) : (
        <FieldError className="text-sm text-danger">{hint}</FieldError>
      )}
    </Field>
  );
}
