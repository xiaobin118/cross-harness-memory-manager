// Optional host-side validation for decoded artifacts. No model, storage,
// prompt or recall dependencies. Callbacks belong to the trusted host.
// A check returns null for acceptance, otherwise a local correction.
// Failed attempts are evidence, never publish them as successful results.
export async function verifyDelivery(attempt,check,retry) {
  if (typeof attempt !== 'function' || typeof check !== 'function'
      || (retry !== undefined && typeof retry !== 'function')) throw new TypeError('invalid validator');
  const first = await attempt();
  const attempts = [first];
  const inspect = result => {
    if (!result || result.error || !Object.hasOwn(result,'actual')) return {status:'failed'};
    const correction = check(result.actual);
    if (correction === undefined || typeof correction?.then === 'function') {
      throw new TypeError('expected a synchronous verdict');
    }
    return correction === null ? {status:'accepted'} : {status:'mismatch',correction};
  };
  let verdict = inspect(first);
  if (verdict.status === 'mismatch' && retry) {
    const next = await retry(verdict.correction);
    attempts.push(next);
    verdict = inspect(next);
  }
  return {status:verdict.status,attempts};
}
