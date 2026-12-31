import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {cases,score} from './sequence-trial.mjs';

test('archived scores replay against the frozen inputs and original regressions',async () => {
  const inputs = await cases();
  const report = JSON.parse(await readFile(new URL('../../docs/sequence-windows.json',import.meta.url),'utf8'));
  assert.equal(inputs.length,11);
  assert.deepEqual(score(inputs.slice(0,8),report.rows.slice(0,8)),report.fresh);
  assert.deepEqual(score(inputs.slice(8),report.rows.slice(8)),report.regression);
  for (const [i,row] of report.rows.entries()) {
    for (const arm of [row.raw,row.ordered]) assert.equal(arm.delivered,inputs[i].mode);
    assert.deepEqual(row.ordered.evidence,inputs[i].mode === 'copy' ? inputs[i].expected.steps : undefined);
  }
});

test('a lucky guess, wrong evidence, extra reads and unfinished replies stay visible',async () => {
  const inputs = await cases();
  function sample(index,delivered,extra={}) {
    const task = inputs[index];
    const arm = {actual:task.expected,delivered,prompt_tokens:1,completion_tokens:2,...extra};
    return score([task],[{id:task.id,ordered:arm,raw:arm}]).ordered;
  }
  assert.equal(sample(0,'hint').grounded,0);
  const wrong = sample(0,'copy',{evidence:inputs[1].expected.steps});
  assert.equal(wrong.passed,1);
  assert.equal(wrong.grounded,0);
  assert.equal(sample(4,'hint').unexpected_hints,1);
  assert.equal(sample(6,'copy').unnecessary,1);
  const failed = sample(4,'override',{error:'unfinished'});
  assert.equal(failed.errors,1);
  assert.equal(failed.passed,0);
  assert.equal(failed.tokens,3);
});

test('swapping a note changes the required answer for exactly the same prompt',async () => {
  const {contrasts,bothCorrect} = await import('./sequence-swap.mjs');
  const groups = await contrasts();
  const report = JSON.parse(await readFile(new URL('../../docs/sequence-swap-windows.json',import.meta.url),'utf8'));
  for (const [first,second] of groups) {
    assert.equal(first.prompt,second.prompt);
    assert.notEqual(first.record,second.record);
    assert.notDeepEqual(first.expected,second.expected);
  }
  assert.deepEqual(bothCorrect(groups,report.rows),report.both_correct);
  assert.deepEqual(score(groups.flat(),report.rows),report.summary);
  const constant = groups.flatMap(([a,b]) => [a,b].map(item => {
    const arm = {actual:a.expected,evidence:item.expected.steps,delivered:'copy',prompt_tokens:1,completion_tokens:1};
    return {id:item.id,raw:arm,ordered:arm};
  }));
  assert.deepEqual(bothCorrect(groups,constant),{raw:0,ordered:0});
});
