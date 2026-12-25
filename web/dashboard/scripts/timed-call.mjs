/** For a `catch`: what ran out of time gives nothing, and every other error is thrown on. */
export function givenUp(error) {
  if (error?.name !== "TimeoutError") throw error;
}

/**
 * Asks for `url` and reads the whole answer: how long that took, in milliseconds, and no `answer` when it was given up
 * after `limit` of them. A control plane that is gone is an error, not a time.
 */
export async function timedCall(url, headers, limit) {
  const started = performance.now();
  const whole = async () => {
    const answer = await fetch(url, { headers, signal: AbortSignal.timeout(limit) });
    await answer.arrayBuffer();
    return answer;
  };
  const answer = await whole().catch(givenUp);
  return { answer, ms: performance.now() - started };
}
