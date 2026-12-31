// Inference only. No fixture IDs, expected artifacts, grader or recall capability.
import {verifyDelivery} from '../../../integrations/recall-clients/delivery.mjs';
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
  return generateChecked(request,ask,copySteps ? actual =>
    isDeepStrictEqual(actual,{steps:copySteps}) ? null :
      '请逐项照录笔记中的 steps 数组，核对首尾和每一项重复动作。共 '+copySteps.length+' 项。'
    : undefined);
}

// A trusted, synchronous validator returns null on success or a correction.
// Validation never replaces the model's artifact. Only one retry is allowed.
export async function generateChecked(request,ask,check) {
  const initial = async () => decode(await ask(request));
  if (!check) return initial();
  const correct = async correction => {
    const [system,...rest] = request.messages;
    const updated = typeof correction === 'string'
      ? {...request,messages:[{...system,content:system.content+correction},...rest]}
      : correction(request);
    return decode(await ask(updated));
  };
  const {status,attempts:[first,retry]} = await verifyDelivery(initial,check,correct);
  if (!retry) return first;
  if (status === 'mismatch') retry.error = 'constraint-mismatch';
  return {...retry,initial:first,prompt_tokens:first.prompt_tokens+retry.prompt_tokens,
    completion_tokens:first.completion_tokens+retry.completion_tokens};
}
