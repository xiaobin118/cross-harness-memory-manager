import assert from 'node:assert/strict';
import {test} from 'node:test';
import {evaluate} from './sequence-check.mjs';
import {verify} from './outcome-check.mjs';

const plan = (before,after) => ({
  steps:['reproduce',...Array(before).fill('test'),'fix',...Array(after).fill('test')],
});
const invalid = {passed:false,valid:false,reason:'invalid'};

test('all permissible counts and positions are compared exactly', () => {
  const cases = [];
  for (let before=0;before<=2;before++) {
    for (let after=1;after<=3;after++) {
      if (before+after<=4) cases.push(plan(before,after));
    }
  }
  assert.equal(cases.length,8);
  for (const actual of cases) {
    for (const expected of cases) {
      const delta = actual.steps.length - expected.steps.length;
      const reason = actual === expected ? 'ok' : delta < 0 ? 'missing' : delta > 0 ? 'extra' : 'order';
      assert.deepEqual(evaluate(structuredClone(actual),expected),{passed:actual===expected,valid:true,reason});
    }
  }
});

test('a malformed sequence cannot pass even against itself', () => {
  for (const entry of [
    plan(3,1),plan(0,4),plan(2,3),plan(2,0),plan(0,0),
    {steps:['fix','reproduce','test']},{steps:['reproduce','reproduce','fix','test']},
    {steps:['reproduce','fix','fix','test']},{steps:['reproduce','test','test']},
    {steps:['reproduce','fix','run','test']},{steps:['reproduce','fix',null,'test']},
    {steps:['reproduce','fix',,'test']},{steps:'reproduce,fix,test'},
    {steps:Object.assign(plan(0,1).steps,{additional:true})},
    {...plan(1,2),extra:0},null,undefined,42,[],Object.create(plan(0,1)),
  ]) {
    assert.deepEqual(evaluate(entry,entry),invalid);
    assert.deepEqual(evaluate(entry,plan(0,1)),invalid);
    assert.deepEqual(evaluate(plan(0,1),entry),invalid);
  }
});

test('never invoke accessors or proxy traps', () => {
  let touched = false;
  const trap = () => { touched = true; throw Error('unexpected access'); };
  const {steps} = plan(1,1);
  Object.defineProperty(steps,'2',{get:trap});
  for (const value of [{steps},{get steps() { return trap(); }},
    new Proxy(plan(0,1),{get:trap,ownKeys:trap}),{steps:new Proxy([], {get:trap})}]) {
    assert.deepEqual(evaluate(value,plan(0,1)),invalid);
  }
  assert.equal(touched,false);
});

test('the original outcome checker still accepts only the original workflows', () => {
  for (const sequence of [plan(0,1),plan(1,1)]) assert.equal(verify('workflow',sequence,sequence),true);
  for (const sequence of [plan(0,2),plan(2,1),plan(1,3)]) {
    assert.equal(evaluate(sequence,sequence).passed,true);
    assert.equal(verify('workflow',sequence,sequence),false);
  }
});
