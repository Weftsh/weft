"use client";

// What the page's address asks, read again as it changes (`asked.ts`).

import { useSearchParams } from "next/navigation";

import { type Asked, askedOf } from "./asked.ts";

export function useAsked(): Asked {
  return askedOf(useSearchParams());
}
