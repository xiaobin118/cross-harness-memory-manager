import assert from 'node:assert/strict';
import {join} from 'node:path';
import {test} from 'node:test';
import {trial} from './model-plan.mjs';

const chm = join(process.cwd(),'chm');
const state = join(process.cwd(),'state');
const ticket = 'c'.repeat(32);
const math = {memory_id:'m101',source_id:'s101',hint:'练过矩阵乘法'};
const denied = {memory_id:'m299',source_id:'s299',hint:'保密'};
const pins = new Map([['math',math],['private',denied]]);
const source = {memory_id:math.memory_id,source_id:math.source_id,harness:'dsh',scope:'project',version:1};
const card = {...source,ticket,hint:math.hint,kind:'knowledge',evidence:'practice'};
const expanded = {...source,body:'intentfixture-math 练过矩阵乘法。尺寸 2×3 和 3×4。'};
const fake = (...items) => ({status:0,stdout:JSON.stringify({schema_version:1,
  status:'ok',truncated:false,warnings:[],items})});
const response = data => ({content:JSON.stringify(data),finish:'stop',prompt_tokens:10,
  completion_tokens:5,request_bytes:150,response_bytes:60});
const run = (arm,ask,exec) => trial(chm,{state,pins},arm,'查证练习尺寸',ask,exec);

test('only the host translates the model choice into a ticket and forwards one source',async () => {
  const calls = [],requests = [];
  const row = await run('on_demand',body => {
    requests.push(body);
    const wire = JSON.stringify(body);
    for (const marker of [ticket,math.memory_id,math.source_id,'expected','on_demand','h07']) {
      assert.ok(!wire.includes(marker));
    }
    if (requests.length === 1) {
      assert.doesNotMatch(wire,/2×3|3×4|intentfixture/);
      assert.deepEqual(body.response_format.schema.properties.read.enum,[0,1]);
      return response({read:1,facts:[],sizes:[]});
    }
    assert.ok(wire.includes(expanded.body));
    assert.ok(!body.response_format.schema.properties.read);
    return response({facts:['matrix'],sizes:['2×3','3×4']});
  },(_,args) => {
    calls.push(args);
    if (calls.length === 1) return fake(card);
    assert.equal(args[args.indexOf('--expand-codex')+1],ticket);
    return fake(expanded);
  });
  assert.equal(requests.length,2);
  assert.equal(calls.length,2);
  assert.equal(row.error,null);
  assert.equal(row.reads,1);
  assert.deepEqual(row.actual,row.supported);
  assert.equal(row.prompt_tokens,20);
  assert.equal(row.completion_tokens,10);
  assert.equal(row.request_bytes,300);
  assert.equal(row.response_bytes,120);
  assert.ok(!JSON.stringify(row).includes(ticket));
});

test('no labels, unsupported guesses and bad answers stay distinguishable',async () => {
  const never = () => assert.fail('unexpected lookup');
  const guess = await run('off',body => {
    assert.deepEqual(JSON.parse(body.messages[1].content).notes,[]);
    return response({facts:['matrix'],sizes:[]});
  },never);
  assert.deepEqual(guess.actual,['matrix']);
  assert.deepEqual(guess.supported,[]);
  const timeout = await run('off',() => ({error:'timeout'}),never);
  assert.equal(timeout.error,'timeout');
  assert.ok(timeout.request_bytes > 0);
  for (const data of [{read:2},{read:-1},{read:1,extra:true},{read:0,facts:['retry','retry']}]) {
    let lookups = 0;
    const row = await run('on_demand',() => response({facts:[],sizes:[],...data}),() => {
      ++lookups;
      return fake(card);
    });
    assert.equal(row.error,'invalid');
    assert.equal(lookups,1);
  }
});

test('private or unexpected material aborts before inference',async () => {
  let requests = 0;
  for (const bad of [{...card,...denied},{...card,hint:'changed'},{...card,scope:'global'}]) {
    await assert.rejects(run('hints',() => requests++,() => fake(bad)));
  }
  assert.equal(requests,0);
});

test('selection can only map visible numbers and does not pass the label dictionary',async () => {
  const select = use => trial(chm,{state,pins},'hints','教我自注意力',body => {
    const schema = body.response_format.schema;
    assert.deepEqual(schema.properties.use.items.enum,[1]);
    assert.doesNotMatch(JSON.stringify(body),/matrix|retry|zh-detail|reproduce/);
    return response({use,sizes:[]});
  },() => fake(card),true);
  assert.deepEqual((await select([1])).actual,['matrix']);
  for (const invalid of [[1,1],[2],['1'],[-1]]) {
    assert.equal((await select(invalid)).error,'invalid');
  }
});
