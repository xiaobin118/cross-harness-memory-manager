// Inference only. No fixture IDs, expected artifacts, grader or recall capability.
import {isDeepStrictEqual} from 'node:util';

function decode(reply) {
  const usage = {prompt_tokens:reply.prompt_tokens ?? 0,completion_tokens:reply.completion_tokens ?? 0};
  if (reply.error || reply.finish !== 'stop') {
    return {...usage,error:reply.error === 'timeout' ? 'timeout' : 'unfinished',actual:null};
  }
  try { return {...usage,actual:JSON.parse(reply.content)}; }
  catch { return {...usage,error:'invalid',actual:null}; }
}

// The caller must explicitly request literal transcription. A normal task
// may intentionally override the note. Never resubmit a transport failure.
export async function generate(request,ask,copySteps) {
  const initial = decode(await ask(request));
  if (!copySteps || initial.error || isDeepStrictEqual(initial.actual,{steps:copySteps})) return initial;
  const [system,...rest] = request.messages;
  const correction = '请逐项照录笔记中的 steps 数组，核对首尾和每一项重复动作。共 '
    + copySteps.length + ' 项。';
  const retry = decode(await ask({...request,messages:[{...system,content:system.content+correction},...rest]}));
  return {...retry,initial,prompt_tokens:initial.prompt_tokens+retry.prompt_tokens,
    completion_tokens:initial.completion_tokens+retry.completion_tokens};
}
