import assert from 'node:assert/strict';
import test from 'node:test';
import {currentWorkflow} from './evaluation/current-workflow.mjs';
import {currentCases} from './evaluation/inputs.mjs';
import {generateChecked} from './evaluation/generate.mjs';
import {artifactRequest} from './evaluation/request.mjs';

const hint = {hint:'组件故障先复现再修复'};
test('current constraints come from the task and allowed hint, never stored steps',async () => {
  for (const {prompt,mode,expected} of await currentCases()) {
    const references = mode === 'hint' ? [hint] : [];
    const check = currentWorkflow(prompt,references)?.check;
    assert.ok(check,prompt);
    assert.equal(check(expected),null);
    assert.ok(check({steps:expected.steps.slice(1)}));
    assert.ok(check({steps:[...expected.steps].reverse()}));
    assert.equal(currentWorkflow(prompt,[{...hint,steps:['test']}]),null);
  }
});

test('decline ambiguous, incomplete, quoted or unsupported constraints',() => {
  for (const prompt of [
    'Use my old checklist.', 'New workflow: reproduce once, delete twice.',
    'New workflow: reproduce once, repair once and test once. New workflow: test twice.',
    'New workflow: reproduce once, repair once and test once. Actually test twice.',
    'Example: New workflow: reproduce once, repair once and test once.',
    'New workflow: reproduce once, repair once and test twelve times.',
    '新流程：复现一次、修复一次、测试三次。改为测试两次。',
  ]) assert.equal(currentWorkflow(prompt,[]),null,prompt);
});

test('generic delivery checks bound retries and report a persistent mismatch',async () => {
  const request = artifactRequest({type:'matrix',prompt:'two rows'},[]);
  const before = structuredClone(request);
  let calls = 0;
  const ask = async () => {
    calls++;
    return {finish:'stop',content:'{"rows":3}',prompt_tokens:5,completion_tokens:3};
  };
  const result = await generateChecked(request,ask,artifact => artifact?.rows === 2 ? null : 'Use two rows.');
  assert.equal(calls,2);
  assert.equal(result.error,'constraint-mismatch');
  assert.equal(result.actual.rows,3);
  assert.deepEqual(request,before);
});

test('normalization keeps the original request and vocabulary, with no fixture answer or ID',() => {
  const prompt = 'New workflow: reproduce once, test twice, repair once and test twice.';
  const contract = currentWorkflow(prompt,[]);
  const request = artifactRequest({type:'workflow',prompt,id:'private',expected:'hidden'},[]);
  const before = structuredClone(request);
  const normalized = contract.normalize(request);
  assert.deepEqual(request,before);
  const data = JSON.parse(normalized.messages.at(-1).content);
  assert.equal(data.request,prompt);
  assert.deepEqual(data.notes,[]);
  assert.deepEqual(data.current_order,['reproduce','test','test','fix','test','test']);
  const limits = normalized.response_format.schema.properties.steps;
  assert.equal(limits.minItems,6);
  assert.equal(limits.maxItems,6);
  assert.deepEqual(limits.items,request.response_format.schema.properties.steps.items);
  assert.doesNotMatch(JSON.stringify(normalized),/private|hidden/);
});

test('archived trials replay with equal first attempts and no historical body',async () => {
  const {readFile} = await import('node:fs/promises');
  const {score,scoreArm} = await import('./evaluation/scoring.mjs');
  const inputs = await currentCases();
  const read = async strategy => JSON.parse(await readFile(
    new URL('../../docs/current-'+strategy+'-windows.json',import.meta.url),'utf8'));
  const counts = await read('counts'), position = await read('position'), direct = await read('direct');
  for (const run of [counts,position]) {
    assert.equal(run.model_sha256,direct.model_sha256);
    assert.equal(run.server_sha256,direct.server_sha256);
    assert.deepEqual(score(inputs.slice(0,4),run.rows.slice(0,4)),run.regression);
    assert.deepEqual(score(inputs.slice(4),run.rows.slice(4)),run.fresh);
    assert.equal(run.retries,run.rows.filter(row => row.ordered.initial).length);
    for (const [i,{raw,ordered}] of run.rows.entries()) {
      assert.deepEqual(raw,counts.rows[i].raw);
      assert.equal(raw.delivered,inputs[i].mode);
      assert.equal(ordered.delivered,inputs[i].mode);
      assert.equal(ordered.evidence,undefined);
      if (ordered.initial) assert.deepEqual(raw,{delivered:ordered.delivered,...ordered.initial});
      else assert.deepEqual(raw,ordered);
    }
  }
  assert.deepEqual(scoreArm(inputs,direct.rows,'ordered'),direct.summary);
  assert.equal(direct.summary.reads,0);
  assert.equal(direct.summary.unexpected_hints,0);
});
