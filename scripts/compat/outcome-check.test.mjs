import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {test} from 'node:test';
import {verify} from './outcome-check.mjs';

const matrix = {rows:2,inner:3,cols:4};
const retry = {retries:3,delay_ms:250};
const workflow = {steps:['reproduce','fix','test']};

test('matrix uses both operand dimensions, including the shared inner axis', () => {
  assert.equal(verify('matrix',{cols:4,rows:2,inner:3},matrix),true);
  assert.equal(verify('matrix',{...matrix,inner:4},matrix),false);
  assert.equal(verify('matrix',{...matrix,rows:4,cols:2},matrix),false);
  for (const dim of [1,64]) {
    const square = {rows:dim,inner:dim,cols:dim};
    assert.equal(verify('matrix',square,square),true);
  }
});

test('retry counts extra attempts after the initial failure and holds a fixed delay', () => {
  assert.equal(verify('retry',{...retry},retry),true);
  assert.equal(verify('retry',{...retry,retries:4},retry),false);
  assert.equal(verify('retry',{retries:1,delay_ms:750},retry),false);
  const once = {retries:0,delay_ms:0};
  assert.equal(verify('retry',once,once),true);
  assert.equal(verify('retry',{...once,delay_ms:1},once),false);
});

test('workflow reproduces and confirms the fix, preserving any required failing test', () => {
  const redGreen = {steps:['reproduce','test','fix','test']};
  assert.equal(verify('workflow',{steps:[...workflow.steps]},workflow),true);
  assert.equal(verify('workflow',redGreen,redGreen),true);
  assert.equal(verify('workflow',workflow,redGreen),false);
  assert.equal(verify('workflow',redGreen,workflow),false);
  for (const steps of [[],['reproduce','fix'],['reproduce','test'],
    ['fix','reproduce','test'],['reproduce','fix','fix','test'],
    ['reproduce','execute','fix','test'],[,'fix','test']]) {
    assert.equal(verify('workflow',{steps},{steps}),false);
  }
});

test('invalid numbers and oversized inputs fail even if both sides match', () => {
  for (const [type,base,key,min,max] of [
    ['matrix',matrix,'rows',1,64],['matrix',matrix,'inner',1,64],['matrix',matrix,'cols',1,64],
    ['retry',retry,'retries',0,32],['retry',retry,'delay_ms',0,60000],
  ]) {
    for (const value of [min-1,max+1,1.2,NaN,Infinity,'1',true,null]) {
      const invalid = {...base,[key]:value};
      assert.equal(verify(type,invalid,invalid),false);
    }
  }
});

test('require exact data fields on both sides without evaluating code or getters', () => {
  assert.equal(verify('unknown',matrix,matrix),false);
  for (const [type,base] of [['matrix',matrix],['retry',retry],['workflow',workflow]]) {
    const incomplete = {...base};
    delete incomplete[Object.keys(base)[0]];
    for (const invalid of [null,[],undefined,JSON.stringify(base),incomplete,
      {...base,extra:true},Object.create(base)]) {
      assert.equal(verify(type,invalid,base),false);
      assert.equal(verify(type,base,invalid),false);
    }
  }
  let accessed = false;
  const accessor = {...matrix,get rows() { accessed = true; return 2; }};
  assert.equal(verify('matrix',accessor,matrix),false);
  const steps = [...workflow.steps];
  Object.defineProperty(steps,'1',{get() { accessed = true; return 'fix'; }});
  assert.equal(verify('workflow',{steps},workflow),false);
  assert.equal(accessed,false);
});

test('every frozen outcome executes and rejects a different valid answer for its type', async () => {
  const tasks = JSON.parse(await readFile(new URL('./outcomes.json',import.meta.url),'utf8'));
  assert.ok(tasks.length);
  for (const {id,type,expected} of tasks) {
    const other = tasks.find(t => t.type === type && JSON.stringify(t.expected) !== JSON.stringify(expected));
    assert.ok(other,id);
    assert.equal(verify(type,structuredClone(expected),expected),true,id);
    assert.equal(verify(type,other.expected,expected),false,id);
  }
});

test('reject object traps and extra array metadata without invoking user code', () => {
  let accessed = false;
  const handler = {getPrototypeOf() { accessed = true; return Object.prototype; }};
  assert.equal(verify('matrix',new Proxy(matrix,handler),matrix),false);
  assert.equal(verify('workflow',{steps:new Proxy(workflow.steps,handler)},workflow),false);
  assert.equal(accessed,false);
  const steps = Object.assign([...workflow.steps],{extra:true});
  assert.equal(verify('workflow',{steps},workflow),false);
});
