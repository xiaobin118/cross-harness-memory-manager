// Trusted host only. Keep the full requests, artifacts and corrections local.
// Matching a source is evidence of agreement, never proof of causality.
import {isDeepStrictEqual} from 'node:util';
import {callActivity} from './cli-transport.mjs';
import {verifyDelivery} from './delivery.mjs';

const hex = (value,size) => typeof value === 'string' && value.length === size && /^[0-9a-f]+$/.test(value);
const validPin = item => hex(item?.memory_id,32) && hex(item.source_id,64)
  && Number.isSafeInteger(item.version) && item.version > 0;
const verdicts = new Set(['matched','contradicted','unknown']);
const outcomes = new Set(['accepted','mismatch','failed']);

function evidence({memory_id,version,source_id},verdict) {
  if (!verdicts.has(verdict)) throw new TypeError('invalid adoption verdict');
  return {memory_id,version,source_id,verdict};
}

function material({memory_id,source_id,version,harness,scope,hint,body,steps}) {
  return {memory_id,source_id,version,harness,scope,hint,body,steps:steps?.slice()};
}

function delivered(records) {
  if (!Array.isArray(records) || !records.length || records.length > 5) return;
  const index = new Map();
  for (const item of records) {
    if (!validPin(item) || index.has(item.memory_id)) return;
    const {hint,body,steps} = item;
    if (body === undefined && hint === undefined) return;
    if (!['claude','codex','dsh'].includes(item.harness) || !['project','global'].includes(item.scope)) return;
    if ([body,hint].some(text => text !== undefined && (typeof text !== 'string' || !text.trim()))) return;
    if (steps !== undefined && (!Array.isArray(steps) || !steps.length
        || steps.some(step => typeof step !== 'string' || !step.trim()))) return;
    index.set(item.memory_id,material(item));
  }
  return index;
}

// A trusted observer can attest the consumer before the final answer exists.
// Do not pass model-provided host names or IDs. Pin these at dispatch.
export function observeDelivery(chm,state,project,taskId,consumer,expected,observed,exec) {
  if (!hex(taskId,32) || typeof project !== 'string' || !project.trim() || /[\0\r\n]/.test(project)
      || !['claude','codex','dsh'].includes(consumer)) return false;
  const pins = delivered(expected);
  if (!pins || !isDeepStrictEqual(pins,delivered(observed))) return false;
  const items = [...pins.values()].map(({memory_id,source_id,version,harness,scope,steps,body}) =>
    ({memory_id,source_id,version,harness,scope,level:steps ? 'checklist' : body ? 'body' : 'hint'}));
  const report = {consumer,status:'ok',items};
  const reply = callActivity(chm,state,['observe','--project='+project,'--task',taskId],report,exec);
  return reply?.task?.task_id === taskId && reply.task.request_observed === true;
}

// Extract observed items independently from the final model request. A getter
// lets the host inspect the last attempt even when it retried. Each predicate
// is synchronous and inspects only the final delivery against one source.
export async function assessDelivery({expected,observed,attempt,check,retry,evaluate}) {
  const pins = delivered(expected);
  const delivery = await verifyDelivery(attempt,check,retry);
  const seen = delivered(typeof observed === 'function' ? observed() : observed);
  const confirmed = !!pins && isDeepStrictEqual(pins,seen);
  const adoption = [];
  if (confirmed) {
    for (const source of pins.values()) {
      const verdict = delivery.status === 'failed' || !evaluate
        ? 'unknown' : evaluate(delivery.attempts.at(-1).actual,{...source});
      adoption.push(evidence(source,verdict));
    }
  }
  return {delivery,assessment:{observed:confirmed,adoption,outcome:delivery.status,attempts:delivery.attempts.length}};
}

// Whitelist every field again at the process boundary. Never serialize the
// delivery object or forward the model's diagnostic text.
export function submitAssessment(chm,state,project,taskId,assessment,exec) {
  if (!hex(taskId,32) || typeof project !== 'string' || !project.trim() || /[\0\r\n]/.test(project)) return false;
  const {observed,adoption,outcome,attempts} = assessment ?? {};
  if (!outcomes.has(outcome) || ![1,2].includes(attempts) || !Array.isArray(adoption)
      || adoption.length > 5 || observed !== (adoption.length > 0)) return false;
  const payload = {observed,adoption:[],outcome,attempts};
  const seen = new Set();
  for (const item of adoption) {
    if (!validPin(item) || seen.has(item.memory_id) || !verdicts.has(item.verdict)
        || (outcome === 'failed' && item.verdict !== 'unknown')) return false;
    seen.add(item.memory_id);
    payload.adoption.push(evidence(item,item.verdict));
  }
  const result = callActivity(chm,state,['assess','--project='+project,'--task',taskId],payload,exec);
  return result?.task?.task_id === taskId;
}
