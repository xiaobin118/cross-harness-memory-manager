// UserPromptSubmit for Claude Code and Codex. No host tokens, transcript,
// prompt text or CHM stderr belong in the UI's diagnostic channel.
import {submit,createReader} from './exchange.mjs';
import {notice,contextText,renderHook} from './presentation.mjs';
export {localAbsolute} from './cli-transport.mjs';

export function runHook(event, chm, state, exec = undefined) {
  if (event?.hook_event_name !== 'UserPromptSubmit') return notice('invalid-input');
  return renderHook(submit(event,chm,state,exec));
}

// Only the trusted host can tell which hints survived compaction. Never infer
// this from prompt contents, session IDs or a prior invocation.
export function runLayeredHook(event, chm, state, retainedTickets = [], exec, onEligible) {
  if (event?.hook_event_name !== 'UserPromptSubmit') return notice('invalid-input');
  const records = submit(event,chm,state,exec,retainedTickets);
  try {
    if (records.status === 'ok') onEligible?.(records.eligible);
    return renderHook(records);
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
    const [chm,state,mode] = process.argv.slice(2);
    if (process.argv.length > 5 || (mode !== undefined && mode !== '--layered-codex')) {
      throw Error('invalid-input');
    }
    const run = mode ? runLayeredHook : runHook;
    const output = run(await readEvent(),chm,state);
    console.log(JSON.stringify(output));
  } catch {
    console.log(JSON.stringify(notice('invalid-input')));
  }
}
