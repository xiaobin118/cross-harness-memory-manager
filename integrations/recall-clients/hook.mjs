// UserPromptSubmit for Claude Code and Codex. No host tokens, transcript,
// prompt text or CHM stderr belong in the UI's diagnostic channel.
import {localAbsolute,notice,submit,createReader} from './exchange.mjs';
export {localAbsolute};

export function runHook(event, chm, state, exec = undefined) {
  return submit(event,chm,state,exec).output;
}

// Only the trusted host can tell which hints survived compaction. Never infer
// this from prompt contents, session IDs or a prior invocation.
export function runLayeredHook(event, chm, state, retainedTickets = [], exec, onEligible) {
  const {status,eligible,output} = submit(event,chm,state,exec,retainedTickets);
  try {
    if (status === 'ok') onEligible?.(eligible);
    return output;
  } catch {
    return notice('invalid-response');
  }
}

// Bind once in the trusted host. Expose only the returned function to a tool.
export function createCodexReader(chm, state, exec = undefined) {
  const read = createReader(chm,state,exec);
  return ticket => {
    const {output} = read(ticket);
    return output.hookSpecificOutput?.additionalContext ?? output.systemMessage;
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
