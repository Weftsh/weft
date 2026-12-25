// What a call threw, as the API's own kind of error, so every form and page says a refusal in the same words. A
// connection's failure is reported on the way.

import { ApiError, DROPPED } from "@weft/sdk";

import { report } from "../errors/client-errors.ts";

/** Whether this refusal is a connection / gateway failure worth reporting after retries are spent. */
function isConnectionFailure(error: ApiError): boolean {
  return error.status === 0 || error.status === 502 || error.status === 503 || error.status === 504;
}

/** An `ApiError` for whatever a call threw: the API's refusal, or the network's failure in words. */
export function asApiError(error: unknown): ApiError {
  if (error instanceof ApiError) {
    // A dropped answer is no failure: whoever asked for it is gone from the page.
    if (error.code !== DROPPED && isConnectionFailure(error)) report(error);
    return error;
  }
  const unavailable = new ApiError(
    0,
    "unavailable",
    "the control plane did not answer: check your connection and try again",
  );
  report(unavailable);
  return unavailable;
}
