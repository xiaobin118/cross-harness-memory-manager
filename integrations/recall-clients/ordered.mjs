// Closed vocabulary for the optional repair checklist hook. Other trusted
// clients can bind their own vocabulary when creating a task context.
export function repairAliases() {
  return new Map([
    ['复现','reproduce'],['修复','fix'],['测试','test'],
    ['reproduce','reproduce'],['fix','fix'],['test','test'],
  ]);
}

// Strict, local extraction from an already authorized body. A host supplies
// the complete vocabulary. No fallback to prose, fuzzy matching or execution.
export function extractSteps(body,aliases) {
  if (typeof body !== 'string' || Buffer.byteLength(body) > 16384 || !(aliases instanceof Map)) {
    return null;
  }
  // Count even malformed secondary labels. Require a complete sentence so a
  // truncated source cannot silently drop its last step.
  if (body.match(/检查单|\bchecklist\b/gi)?.length !== 1 || /```|~~~/.test(body)) return null;
  // Removing surrounding prose must not turn a warning or an example
  // into apparent evidence. Ambiguous records need owner review.
  if (/["“”‘’「」『』]|(?:^|\n)\s*>|(?:^|\s)'|过期|废弃|失效|撤销|作废|禁用|示例|反例|不要|禁止|勿用|仅供参考/.test(body)
      || /\b(?:obsolete|withdrawn|revoked|deprecated|example|invalid|never|discard|ignore|outdated|cancelled|canceled|not)\b|n't\b/i.test(body)) return null;
  const match = /(?:^|[。！？!?\n]|\.[ \t])[ \t]*(?:(?:上次(?:的)?)?检查单|(?:(?:last|previous) )?checklist)[ \t]*[:：]([^\r\n。.!?！？]{1,512})(?:。(?![。…])|\.(?=\s|$))/i.exec(body);
  if (!match) return null;
  const list = match[1];
  const separator = /、|，|,|->|→/.exec(list)?.[0];
  if (!separator) return null;
  const steps = list.split(separator);
  if (steps.length > 32) return null;

  const vocabulary = new Map();
  const validWord = /^[a-zA-Z0-9\p{Script=Han}]+(?:[ -][a-zA-Z0-9\p{Script=Han}]+)*$/u;
  for (const [word,action] of aliases) {
    if (typeof word !== 'string' || !validWord.test(word)
        || typeof action !== 'string' || !/^[a-z][a-z0-9_-]{0,31}$/.test(action)) return null;
    const key = word.toLowerCase();
    if (vocabulary.has(key) && vocabulary.get(key) !== action) return null;
    vocabulary.set(key,action);
  }
  const result = [];
  for (const step of steps) {
    const word = step.replace(/^[ \t]+|[ \t]+$/g,'');
    if (!validWord.test(word)) return null;
    const action = vocabulary.get(word.toLowerCase());
    if (!action) return null;
    result.push(action);
  }
  return result;
}
