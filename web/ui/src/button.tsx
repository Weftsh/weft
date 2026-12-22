"use client";

// A button: the UI SDK's, which stays pending while the promise its action returns is running (so it cannot
// be pressed twice), announces slow actions, and can stay focusable while disabled. Its words may follow its state,
// so a slow action says it is under way ("Installing…"). A button with no text must be named: the type asks for
// `aria-label` (decision 0042, rules for browser agents).

import { Button as SdkButton, type ButtonState } from "@ui-sdk/react/button";
import type { ComponentProps, ReactNode } from "react";

import { cx } from "./cx.ts";

/** `link` reads as a word in a sentence: a small change offered beside what it changes ("Change"). */
export type ButtonVariant = "primary" | "secondary" | "danger" | "ghost" | "link";

const VARIANTS: Record<ButtonVariant, string> = {
  primary: "bg-primary text-primary-foreground hover:bg-primary/90",
  secondary: "border border-border bg-card text-foreground hover:bg-muted",
  danger: "bg-danger text-danger-foreground hover:bg-danger/90",
  ghost: "text-foreground hover:bg-muted",
  link: "text-accent underline-offset-4 hover:underline",
};

/** `wrap` lets a long label break (Confirm's danger subject) without fighting `h-*` / `nowrap` in `cx`. */
export const buttonClass = (
  variant: ButtonVariant = "secondary",
  size: "sm" | "md" = "md",
  opts?: { wrap?: boolean },
) =>
  cx(
    opts?.wrap
      ? "inline-flex min-w-0 items-center justify-center gap-2 whitespace-normal wrap-anywhere rounded-md font-medium"
      : "inline-flex shrink-0 items-center justify-center gap-2 whitespace-nowrap rounded-md font-medium",
    "transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring",
    "disabled:pointer-events-none disabled:opacity-50 aria-disabled:opacity-50 data-pending:opacity-70",
    variant === "link"
      ? "text-sm"
      : size === "sm"
        ? opts?.wrap
          ? "min-h-8 px-3 py-1.5 text-sm"
          : "h-8 px-3 text-sm"
        : opts?.wrap
          ? "min-h-10 h-auto px-4 py-2 text-sm"
          : "h-10 px-4 text-sm",
    VARIANTS[variant],
  );

type Named =
  | { children: ReactNode | ((state: ButtonState) => ReactNode); "aria-label"?: string }
  | { children?: never; "aria-label": string };

export type ButtonProps = Omit<ComponentProps<typeof SdkButton>, "children" | "className"> &
  Named & { variant?: ButtonVariant; size?: "sm" | "md"; className?: string };

export function Button({ variant, size, className, ...props }: ButtonProps) {
  return <SdkButton {...props} className={cx(buttonClass(variant, size), className)} />;
}
