// UserPromptSubmit for Claude Code and Codex. No host tokens, transcript,
// prompt text or CHM stderr belong in the UI's diagnostic channel.
import {withActivity} from './activity.mjs';
import {submit,createReader} from './exchange.mjs';
import {notice,contextText,renderHook} from './presentation.mjs';
export {localAbsolute} from './cli-transport.mjs';

export function runHook(event, chm, state, exec = undefined, consumer, profile = false) {
  if (event?.hook_event_name !== 'UserPromptSubmit') return notice('invalid-input');
  const records = submit(event,chm,state,exec,undefined,profile);
  return withActivity(renderHook(records),chm,state,event.cwd,consumer,exec,records.status,records.items);
}

// Only the trusted host can tell which hints survived compaction. Never infer
// this from prompt contents, session IDs or a prior invocation.
export function runLayeredHook(event, chm, state, retainedTickets = [], exec, onEligible, consumer) {
  if (event?.hook_event_name !== 'UserPromptSubmit') return notice('invalid-input');
  const records = submit(event,chm,state,exec,retainedTickets);
  try {
    if (records.status === 'ok') onEligible?.(records.eligible);
    return withActivity(renderHook(records),chm,state,event.cwd,consumer,exec,records.status,records.items);
  } catch {
    return notice('invalid-response');
  }
}

// Bind once in the trusted host. Expose only the returned function to a tool.
export function createCodexReader(chm, state, exec = undefined) {
  const read = createReader(chm,state,exec);
  return ticket => {
    const records = read(ticket);
    return records.status === 'ok' ? contextText(records) : notice(records.status).systemMessage;
  };
}

export async function readEvent() {
  const chunks = [];
  let size = 0;
  for await (const chunk of process.stdin) {
    size += chunk.length;
    if (size > 256 * 1024) throw Error('invalid-input');
    chunks.push(chunk);
  }
  return JSON.parse(Buffer.concat(chunks).toString('utf8'));
}

if (import.meta.main) {
  try {
    const [chm,state,...options] = process.argv.slice(2);
    const layered = options[0] === '--layered-codex';
    const profile = options[0] === '--profile';
    if (layered || profile) options.shift();
    if (options.length > 1 || (options.length && !(options[0] === '--activity-codex'
        || (!layered && options[0] === '--activity-claude')))) throw Error('invalid-input');
    const consumer = options[0]?.slice('--activity-'.length);
    const event = await readEvent();
    const output = layered ? runLayeredHook(event,chm,state,[],undefined,undefined,consumer)
      : runHook(event,chm,state,undefined,consumer,profile);
    console.log(JSON.stringify(output));
  } catch {
    console.log(JSON.stringify(notice('invalid-input')));
  }
}
