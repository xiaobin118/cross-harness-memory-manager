// Project lookup is performed by CHM using the existing trusted mapping.
// The hook reports what it returns, not a verified model request or outcome.
import {callActivity,isRecallStatus,localAbsolute} from './cli-transport.mjs';

const hosts = new Set(['claude','codex','dsh']);
const id = value => typeof value === 'string' && /^[0-9a-f]{32}$/.test(value);

export function recordActivity(chm,state,cwd,record,exec) {
  if (!localAbsolute(cwd) || !record) return;
  const {consumer,status,items} = record;
  if (!hosts.has(consumer) || !Array.isArray(items) || items.length > 5
      || !(items.length ? status === 'ok' : isRecallStatus(status))) return;
  const checked = [];
  const seen = new Set();
  for (const item of items) {
    const {memory_id,source_id,version,harness,scope,level} = item ?? {};
    if (!id(memory_id) || seen.has(memory_id) || typeof source_id !== 'string' || !/^[0-9a-f]{64}$/.test(source_id)
        || !Number.isSafeInteger(version) || version < 1 || !hosts.has(harness)
        || !['project','global'].includes(scope)
        || !(level === 'body' || level === 'hint' || (consumer === 'codex' && level === 'checklist'))) return;
    seen.add(memory_id);
    checked.push({memory_id,source_id,version,harness,scope,level});
  }
  const reply = callActivity(chm,state,['record','--cwd',cwd],{consumer,status,items:checked},exec);
  if (id(reply?.task?.task_id)) return reply.task.task_id;
}

export function withActivity(output,chm,state,cwd,consumer,exec,status,references,sources = references) {
  if (!consumer || (!references.length && !isRecallStatus(status))) return output;
  const items = references.map((ref,i) => ({
    ...sources[i],level:ref.steps ? 'checklist' : ref.body ? 'body' : 'hint',
  }));
  const task = recordActivity(chm,state,cwd,{consumer,status,items},exec);
  if (!task) return output;
  return {...output,systemMessage:output.systemMessage+' · 任务 '+task};
}
