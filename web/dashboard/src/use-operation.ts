"use client";

// One operation's answer, read when a page opens and again on `reload()`: what it answered, or why it refused.

import { ApiError, call, type Inputs, type OperationId } from "@weft/sdk";
import type { Outputs } from "@weft/sdk";
import { useCallback, useEffect, useState } from "react";

export interface Read<T> {
  readonly data?: T;
  readonly error?: ApiError;
  readonly loading: boolean;
  readonly reload: () => void;
}

/** An `ApiError` for whatever a call threw: the API's refusal, or the network's failure in words. */
export function asApiError(error: unknown): ApiError {
  if (error instanceof ApiError) return error;
  return new ApiError(0, "unavailable", "the control plane did not answer: check your connection and try again");
}

export function useOperation<Id extends OperationId>(id: Id, inputs: Inputs[Id]): Read<Outputs[Id]> {
  const key = JSON.stringify(inputs);
  const [round, setRound] = useState(0);
  const [state, setState] = useState<{ data?: Outputs[Id]; error?: ApiError; loading: boolean }>({ loading: true });
  useEffect(() => {
    const stop = new AbortController();
    setState((was) => ({ ...was, loading: true }));
    call(id, JSON.parse(key) as Inputs[Id], { signal: stop.signal }).then(
      (data) => setState({ data, loading: false }),
      (error: unknown) => stop.signal.aborted || setState({ error: asApiError(error), loading: false }),
    );
    return () => stop.abort();
  }, [id, key, round]);
  const reload = useCallback(() => setRound((n) => n + 1), []);
  return { ...state, reload };
}
