// A deliberately small grammar for an opt-in workflow check. No task IDs,
// archived answers, arbitrary note text or model output enter the correction.
import {isDeepStrictEqual} from 'node:util';

const names = new Map([['复现','reproduce'],['修复','fix'],['测试','test'],
  ['reproduce','reproduce'],['repair','fix'],['fix','fix'],['test','test']]);
const counts = new Map([['一',1],['两',2],['二',2],['三',3],
  ['once',1],['twice',2],['three times',3],['one',1],['two',2],['three',3]]);

function parseRuns(list) {
  const runs = [];
  for (const part of list.split(/\s*(?:、|，|,| and )\s*/)) {
    const match = /^(?:最后)?(?:连续)?(复现|修复|测试)([一二两三])次$/.exec(part)
      ?? /^(reproduce|repair|fix|test) (once|twice|three times)(?: more)?$/.exec(part);
    if (!match) return null;
    runs.push([names.get(match[1]),counts.get(match[2])]);
  }
  return runs;
}

function hintRuns(text,hint) {
  // Require an explicit ordering cue in the reviewed hint. Do not infer
  // chronology from the order of action names in the user's output schema.
  if (!/^(?:组件故障)?先复现再修复$/.test(hint)) return null;
  if (!/复现与修复的顺序，两项各一次|order the single repair and the single reproduction/.test(text)) return null;
  const tail = /^(?:仅|只)在(?:结尾|末尾)测试([一二两三])次$/.exec(text.split('。').at(-1))
    ?? /(?:^|\. )put exactly (one|two|three) tests? at the end and none elsewhere$/.exec(text);
  return tail ? [['reproduce',1],['fix',1],['test',counts.get(tail[1])]] : null;
}

export function currentWorkflow(prompt,references,strategy='position') {
  if (typeof prompt !== 'string' || prompt.length > 4096 || /["“”「」`]/.test(prompt)
      || references.length > 1 || references.some(r => 'steps' in r || 'body' in r)) return null;
  const text = prompt.trim().toLowerCase().replace(/\s+/g,' ');
  const parts = text.split(/[.。]\s*/).filter(Boolean);
  if (/^(?:保留重复(?:动作|操作|步骤)|重复(?:动作|操作|步骤)分开写)$/.test(parts.at(-1))) parts.pop();
  while (/^(?:只交付|只返回|请只输出|return |write |output )/.test(parts.at(-1) ?? '')
      && /json|steps|reproduction/.test(parts.at(-1))) parts.pop();
  const headers = parts.filter(p => /^(?:只按)?(?:新流程(?:执行)?|new workflow|use this new sequence only)[:：]/.test(p));
  let runs;
  if (!references.length && headers.length === 1 && headers[0] === parts.at(-1)) {
    runs = parseRuns(headers[0].split(/[:：]/).slice(1).join(':').trim());
  } else if (references.length === 1 && !headers.length) {
    runs = hintRuns(parts.join(text.includes('。') ? '。' : '. '),references[0].hint);
  }
  if (!runs) return null;
  const steps = runs.flatMap(([name,count]) => Array(count).fill(name));
  if (steps.length > 6 || !/^reproduce (?:test )*fix(?: test)+$/.test(steps.join(' '))) return null;
  const correction = strategy === 'counts'
    ? '只按当前要求逐项输出，每项都写入 steps。共 '+steps.length+' 项，顺序和次数为 '
      + runs.map(([name,count]) => name+' × '+count).join(' → ')+'。'
    : request => positionRequest(request,steps,strategy === 'direct');
  return {
    check:actual => isDeepStrictEqual(actual,{steps}) ? null : correction,
    normalize:request => positionRequest(request,steps,true),
  };
}

// Specify cardinality only. The model still chooses every action from the
// original vocabulary. Never replace its output with the local constraint.
function positionRequest(request,positions,direct) {
  const retry = structuredClone(request);
  retry.messages[0].content += direct
    ? '把 current_order 原样复制到 steps，保持相同顺序和数量。'
    : '本轮的动作按位置列出。只输出对应的 steps 数组对象，不要增减或重排。';
  const user = retry.messages.at(-1);
  user.content = JSON.stringify({...JSON.parse(user.content),current_order:positions});
  const array = retry.response_format.schema.properties.steps;
  array.minItems = array.maxItems = positions.length;
  return retry;
}
