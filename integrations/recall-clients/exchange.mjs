// Internal records and authorization pins. No harness event or display text.
import {isRecallStatus,localAbsolute,runRecall} from './cli-transport.mjs';

const reject = status => ({status,items:[],eligible:[]});
const id = value => typeof value === 'string' && /^[a-zA-Z0-9_.:-]+$/.test(value);
const isTicket = value => typeof value === 'string' && /^[0-9a-f]{32}$/.test(value);

// Charge exactly the escaped JSON shared by all client renderers.
export function encodeRecords({items,truncated,warnings}) {
  return JSON.stringify({items,truncated,warnings})
    .replaceAll('<','\\u003c').replaceAll('>','\\u003e');
}

// Profile responses are terminal hints. A body or expansion ticket is a protocol error.
function validProfile(item,items) {
  const {memory_id,source_id,harness,hint,kind,evidence} = item;
  return !('body' in item || 'ticket' in item)
    && /^[0-9a-f]{32}$/.test(memory_id) && /^[0-9a-f]{64}$/.test(source_id)
    && !items.some(i=>i.memory_id === memory_id)
    && ['dsh','claude','codex'].includes(harness)
    && ['knowledge','progress','preference','experience','background'].includes(kind)
    && ['user','practice','inferred'].includes(evidence)
    && (kind !== 'preference' || evidence === 'user')
    && typeof hint === 'string' && !!hint.trim() && Buffer.byteLength(hint) <= 384 && !/\p{Cc}/u.test(hint);
}

function validate(reply, {retained, expand, profile}) {
  if (reply?.schema_version !== 1) return reject('invalid-response');
  if (isRecallStatus(reply.status)) return reject(reply.status);
  if (reply.status !== 'ok' || !Array.isArray(reply.items) || !reply.items.length || reply.items.length > (expand ? 1 : 5)
      || typeof reply.truncated !== 'boolean' || !Array.isArray(reply.warnings)
      || reply.warnings.some(reason => !isRecallStatus(reason))) {
    return reject('invalid-response');
  }
  const items = [];
  const eligible = [];
  for (const item of reply.items) {
    const {memory_id,version,source_id,harness,scope,body} = item ?? {};
    if (!id(memory_id) || !id(source_id) || !id(harness)
        || !Number.isSafeInteger(version) || version <= 0
        || !['project','global'].includes(scope)) {
      return reject('invalid-response');
    }
    const source = {memory_id,version,source_id,harness,scope};
    if (profile) {
      if (!validProfile(item,items)) return reject('invalid-response');
      const {hint,kind,evidence} = item;
      items.push({...source,hint,kind,evidence});
    } else if (retained) {
      const {hint,ticket,kind,evidence} = item;
      if (body !== undefined || !isTicket(ticket) || typeof hint !== 'string' || !hint.trim()
          || !id(kind) || !id(evidence)) return reject('invalid-response');
      eligible.push({ticket,kind,...source,truncated:reply.truncated});
      if (!retained.has(ticket)) items.push({...source,hint,ticket,kind,evidence});
    } else {
      if (typeof body !== 'string' || !body) return reject('invalid-response');
      items.push({...source,body});
    }
  }
  const result = {status:'ok',items,eligible,truncated:reply.truncated,warnings:reply.warnings};
  if (Buffer.byteLength(encodeRecords(result)) > (expand ? 262144 : 8000)) return reject('budget-exceeded');
  return result;
}

export function submit({cwd,prompt}, chm, state, exec, retainedTickets, profile = false) {
  if (profile && retainedTickets !== undefined) return reject('invalid-input');
  if (retainedTickets !== undefined && (!Array.isArray(retainedTickets) || !retainedTickets.every(isTicket))) {
    return reject('invalid-input');
  }
  const retained = retainedTickets === undefined ? undefined : new Set(retainedTickets);
  if (!localAbsolute(chm) || !localAbsolute(state)) return reject('invalid-config');
  if (!localAbsolute(cwd)
      || typeof prompt !== 'string' || !prompt.trim() || prompt.includes('\0')) {
    return reject('invalid-input');
  }
  if (Buffer.byteLength(prompt) > 16384) return reject('query-too-long');
  return invoke(chm,state,exec,{cwd, input:prompt, retained, profile});
}

export function createReader(chm, state, exec) {
  return ticket => {
    if (!isTicket(ticket)) return reject('invalid-input');
    try {
      const cwd = process.cwd();
      if (!localAbsolute(chm) || !localAbsolute(state) || !localAbsolute(cwd)) {
        return reject('invalid-config');
      }
      return invoke(chm,state,exec,{cwd,expand:ticket});
    } catch {
      return reject('unavailable');
    }
  };
}

function invoke(chm, state, exec, {cwd, input, retained, expand, profile}) {
  const {error,reply} = runRecall(chm,state,exec,{cwd,input,layered:!!retained,expand,profile});
  if (error) return reject(error);
  return validate(reply,{retained,expand,profile});
}
