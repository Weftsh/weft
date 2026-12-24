"use client";

// A button: the UI SDK's, which stays pending while the promise its action returns is running (so it cannot
// be pressed twice), announces slow actions, and can stay focusable while disabled. Its words may follow its state,
// so a slow action says it is under way ("Installing…"). A button with no text must be named: the type asks for
// `aria-label` (decision 0042, rules for browser agents).

import { Button as SdkButton, type ButtonState } from "@ui-sdk/react/button";
import type { ComponentProps, ReactNode } from "react";

import { dressed, own } from "./cx.ts";

/** `link` reads as a word in a sentence: a small change offered beside what it changes ("Change"). */
export type ButtonVariant = "primary" | "secondary" | "danger" | "ghost" | "link";

const VARIANTS = {
  primary: "own:bg-primary own:text-primary-foreground own:hover:bg-primary/90",
  secondary: "own:border own:border-border own:bg-card own:text-foreground own:hover:bg-muted",
  danger: "own:bg-danger own:text-danger-foreground own:hover:bg-danger/90",
  ghost: "own:text-foreground own:hover:bg-muted",
  link: "own:min-h-6 own:min-w-6 own:text-accent own:underline-offset-4 own:hover:underline",
} as const satisfies Record<ButtonVariant, string>;

export const buttonClass = (variant: ButtonVariant = "secondary", size: "sm" | "md" = "md") =>
  own(
    "own:inline-flex own:shrink-0 own:items-center own:justify-center own:gap-2 own:whitespace-nowrap own:rounded-md own:text-sm own:font-medium",
    "own:transition-colors own:focus-visible:outline-2 own:focus-visible:outline-offset-2 own:focus-visible:outline-ring",
    "own:disabled:pointer-events-none own:disabled:opacity-50 own:aria-disabled:opacity-50 own:data-pending:opacity-70",
    variant === "link" ? "" : size === "sm" ? "own:h-8 own:px-3" : "own:h-10 own:px-4",
    VARIANTS[variant],
  );

type Named =
  | { children: ReactNode | ((state: ButtonState) => ReactNode); "aria-label"?: string }
  | { children?: never; "aria-label": string };

export type ButtonProps = Omit<ComponentProps<typeof SdkButton>, "children" | "className"> &
  Named & { variant?: ButtonVariant; size?: "sm" | "md"; className?: string };

export function Button({ variant, size, className, ...props }: ButtonProps) {
  return <SdkButton {...props} className={dressed(buttonClass(variant, size), className)} />;
}
