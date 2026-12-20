"use client";

// The server size of a cloud account, picked from those the provider offers in its region: a native select, so the
// browser's own picker opens on a phone, listing each size with its vCPUs, memory, disk and monthly price. Until the
// sizes are read, it offers the size the account has (or the one Weft picks), so nothing waits on the provider.

import type { CloudSizes } from "@weft/sdk";
import { SelectField } from "@weft/ui";
import { useId } from "react";

import { defaultSize, sizeLabel } from "./size-words.ts";

interface Props {
  readonly provider: string;
  readonly label: string;
  /** The sizes read from the provider, once they are. */
  readonly offered: CloudSizes | undefined;
  readonly value: string;
  readonly onChange: (size: string) => void;
  readonly name?: string;
  readonly disabled?: boolean;
  readonly description?: string;
}

export function SizePicker({ provider, label, offered, value, onChange, name, disabled, description }: Props) {
  const id = useId();
  const fallback = value || defaultSize(provider);
  const listed = offered?.sizes ?? [];
  const known = listed.some((s) => s.size === fallback);
  return (
    <div className="grid min-w-0 content-start gap-1.5">
      <SelectField
        name={name ?? `size-${id}`}
        label={label}
        value={fallback}
        onChange={onChange}
        disabled={disabled}
        options={[
          ...(known
            ? []
            : [{ value: fallback, label: `${fallback}${fallback === defaultSize(provider) ? " (default)" : ""}` }]),
          ...listed.map((size) => ({ value: size.size, label: sizeLabel(size) })),
        ]}
      />
      {description ? <p className="text-xs text-muted-foreground">{description}</p> : null}
    </div>
  );
}
