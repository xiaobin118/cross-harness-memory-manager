// Host-only views. Both access paths share the same single-use and version checks.
import {submit,createReader} from './exchange.mjs';
import {requestsSource} from './read-policy.mjs';

const denied = () => ({success:false,text:'CHM recall · restricted'});
const pin = ({memory_id,source_id,version,harness,scope}) =>
  JSON.stringify([memory_id,source_id,version,harness,scope]);

export function createTrustedSession(chm,state,{exec,readPolicy} = {}) {
  const explicit = readPolicy === 'explicit';
  if (readPolicy !== undefined && !explicit) throw Error('invalid read policy');
  const empty = status => ({items:[],turn:{additionalContext:'',tickets:[],status,
    ...(explicit ? {readableTickets:[]} : {})}});
  const cwd = process.cwd();
  const reader = createReader(chm,state,exec);
  const active = new Map();
  const reset = () => active.clear();

  function prepare(prompt,retainedTickets = []) {
    reset();
    try {
      if (process.cwd() !== cwd) return empty('unmapped');
      // Retention affects delivery only. Rebuild authority from the current eligible pins.
      const event = {hook_event_name:'UserPromptSubmit',cwd,prompt};
      const {status,items,eligible,output} = submit(event,chm,state,exec,retainedTickets);
      if (status !== 'ok') return empty(status);
      for (const item of eligible) {
        if (active.has(item.ticket)) {
          reset();
          return empty('invalid-response');
        }
        active.set(item.ticket,pin(item));
      }
      const additionalContext = output.hookSpecificOutput?.additionalContext ?? '';
      const turn = {additionalContext,tickets:[...active.keys()],status:'ok'};
      if (explicit) {
        const sources = eligible.filter(i => i.kind !== 'preference');
        reset();
        if (sources.length === 1 && sources[0].truncated === false
            && ['knowledge','progress','experience','background'].includes(sources[0].kind)
            && requestsSource(prompt)) {
          active.set(sources[0].ticket,pin(sources[0]));
        }
        turn.readableTickets = [...active.keys()];
      }
      return {turn,items};
    } catch {
      reset();
      return empty('unavailable');
    }
  }

  function call(args) {
    try {
      if (process.cwd() !== cwd) {
        reset();
        return denied();
      }
      if (!args || typeof args !== 'object' || Array.isArray(args)
          || Reflect.ownKeys(args).length !== 1) return denied();
      const ticket = Object.getOwnPropertyDescriptor(args,'ticket')?.value;
      if (!active.has(ticket)) return denied();
      const expected = active.get(ticket);
      if (explicit) reset(); // Spend the attempt even on a failed or stale read.
      const {status,items,output} = reader(ticket);
      if (status !== 'ok') {
        active.delete(ticket);
        return {success:false,text:output.systemMessage};
      }
      if (items.length !== 1 || pin(items[0]) !== expected) {
        active.delete(ticket);
        return denied();
      }
      return {success:true,text:output.hookSpecificOutput.additionalContext,material:items[0]};
    } catch {
      reset();
      return denied();
    }
  }

  return {prepare,call,reset};
}
