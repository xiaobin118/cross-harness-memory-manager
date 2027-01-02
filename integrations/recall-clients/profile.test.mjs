import {test} from 'node:test';
import assert from 'node:assert/strict';
import {join} from 'node:path';
import {runHook} from './hook.mjs';
import {hookConfig} from './configure.mjs';
import {recall} from '../recall-dsh/index.mjs';

const cwd = process.cwd(), chm = join(cwd,'mock cli'), state = join(cwd,'state');
const event = {cwd,hook_event_name:'UserPromptSubmit',prompt:'教我 Self-Attention'};
const pin = {memory_id:'a'.repeat(32),source_id:'b'.repeat(64),harness:'claude',scope:'project',version:2};
const card = {...pin,kind:'knowledge',evidence:'practice',hint:'掌握 <矩阵乘法>'};
const ok = {schema_version:1,status:'ok',items:[card],truncated:false,warnings:[]};
const reply = value => ({status:0,stdout:JSON.stringify(value)});

test('profile flags are explicit, compatible with activity and mutually exclusive with expansion modes',() => {
  for (const host of ['claude','codex']) {
    const config = hookConfig(host,chm,state,'--profile','--activity');
    const hand = config.hooks.UserPromptSubmit[0].hooks[0];
    for (const command of [hand.command,hand.commandWindows].filter(Boolean)) {
      assert.ok(command.endsWith(' --profile --activity-'+host));
    }
    assert.throws(() => hookConfig(host,chm,state,'--profile','--layered-codex'));
    assert.throws(() => hookConfig(host,chm,state,'--task-codex','--profile'));
  }
  let args;
  runHook({...event,profile:true},chm,state,(_,a)=>{ args=a; return reply(ok); });
  assert.ok(!args.includes('--profile'));
});

test('all consumers return approved profile hints, no body or ticket, activity metadata only',async t => {
  const log = t.mock.method(console,'error',()=>{});
  for (const consumer of ['claude','codex','dsh']) {
    const calls = [];
    const send = (_,args,input) => {
      calls.push({args,input});
      return JSON.stringify(args.includes('recall') ? ok : {schema_version:1,task:{task_id:'c'.repeat(32)}});
    };
    const text = consumer === 'dsh'
      ? await recall({profile:true,activity:true},cwd,event.prompt,new AbortController().signal,send)
      : runHook(event,chm,state,(exe,args,opts)=>({status:0,stdout:send(exe,args,opts.input)}),
        consumer,true).hookSpecificOutput.additionalContext;
    assert.equal(calls.length,2);
    assert.ok(calls[0].args.includes('--query-stdin') && calls[0].args.includes('--profile'));
    assert.equal(calls[0].input,event.prompt);
    assert.doesNotMatch(text,/<|>|ticket|body/);
    const data = JSON.parse(text.split('\n').at(-1));
    assert.deepEqual(data.items ?? data,[card]);
    assert.deepEqual(JSON.parse(calls[1].input),{consumer,status:'ok',items:[{...pin,level:'hint'}]});
  }
  assert.match(log.mock.calls[0].arguments[0],/1 条提示/);
});

test('invalid or unmatched profiles never fall back to full text in hooks or standalone plugin',async t => {
  t.mock.method(console,'error',()=>{});
  for (const value of [
    {...ok,status:'no-match',items:[]}, {...ok,items:[card,card]},
    ...[{ticket:'d'.repeat(32)},{body:'sensitive'},{hint:' '},{hint:'学'.repeat(129)},
        {hint:'a\nb'},{kind:'preference'},{kind:'bogus'},{evidence:'secret'},
        {harness:'unknown'},{source_id:'path'}].map(change=>({...ok,items:[{...card,...change}]})),
  ]) {
    let calls = 0;
    const result = runHook(event,chm,state,()=>{ calls++;return reply(value); },undefined,true);
    assert.ok(!result.hookSpecificOutput);
    assert.equal(await recall({profile:true},cwd,event.prompt,new AbortController().signal,
      ()=>{calls++;return JSON.stringify(value);}),undefined);
    assert.equal(calls,2);
  }
});
