import test from 'node:test';
import assert from 'node:assert/strict';
import {generate} from './evaluation/generate.mjs';
import {artifactRequest} from './evaluation/request.mjs';

const steps = ['reproduce','test','fix','test'];
const request = artifactRequest({type:'workflow',prompt:'Copy the checklist',expected:'hidden'},
  [{hint:'check',steps,ticket:'private',source_id:'private'}]);
const reply = actions => ({finish:'stop',content:JSON.stringify({steps:actions}),prompt_tokens:20,completion_tokens:5});

test('only visible reference fields enter the model request',() => {
  assert.doesNotMatch(JSON.stringify(request),/expected|hidden|private|ticket|source_id/);
});

test('exact copies retry once from the same authorized data without mutating the request',async () => {
  let calls = 0;
  const before = structuredClone(request);
  const result = await generate(request,async body => {
    if (++calls === 1) return reply(steps.slice(0,-1));
    assert.deepEqual(body.messages[1],before.messages[1]);
    assert.notDeepEqual(body.messages[0],before.messages[0]);
    return reply(steps);
  },steps);
  assert.deepEqual(request,before);
  assert.equal(calls,2);
  assert.deepEqual(result.initial.actual.steps,steps.slice(0,-1));
  assert.deepEqual(result.actual.steps,steps);
  assert.equal(result.prompt_tokens+result.completion_tokens,50);
});

test('no retry on a match, transport failure or absent copy contract',async () => {
  for (const [answer,copy] of [[reply(steps),steps],[{error:'timeout'},steps],[reply([]),undefined]]) {
    let calls = 0;
    await generate(request,async () => {calls++;return answer;},copy);
    assert.equal(calls,1);
  }
});

test('retry cannot hide a failed second answer',async () => {
  let calls = 0;
  const result = await generate(request,async () => ++calls === 1 ? reply([]) : {error:'timeout'},steps);
  assert.equal(result.error,'timeout');
  assert.equal(result.actual,null);
  assert.equal(calls,2);
});
