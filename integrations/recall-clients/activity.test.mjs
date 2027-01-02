import {test} from 'node:test';
import assert from 'node:assert/strict';
import {join} from 'node:path';
import {hookConfig} from './configure.mjs';
import {runHook,runLayeredHook} from './hook.mjs';
import {runTaskHook} from './task-context.mjs';
import {recordActivity} from './activity.mjs';

const cwd = process.cwd();
const chm = join(cwd,'mock chm');
const state = join(cwd,'mock state');
const event = {hook_event_name:'UserPromptSubmit',cwd,prompt:'修复 React 故障前，请查上次项目笔记中的操作流程。'};
const source = {memory_id:'a'.repeat(32),source_id:'b'.repeat(64),harness:'dsh',scope:'project',version:2};
const card = {...source,kind:'experience',ticket:'c'.repeat(32),hint:'private',evidence:'practice'};
const body = {...source,body:'项目记录。上次检查单：复现、测试、修复、测试。'};
const task_id = 'd'.repeat(32);
const result = reply => ({status:0,stdout:JSON.stringify({schema_version:1,...reply})});
const ok = (...items) => result({items,status:items.length ? 'ok' : 'no-match',truncated:false,warnings:[]});
const record = {consumer:'codex',status:'ok',items:[{...source,level:'body'}]};

test('configuration pins the client separately from an optional Codex mode',() => {
  for (const host of ['claude','codex']) {
    const handler = (...flags) => hookConfig(host,chm,state,...flags).hooks.UserPromptSubmit[0].hooks[0];
    assert.doesNotMatch(handler().command,/ --activity-(?:claude|codex)$/);
    const generated = handler('--activity');
    for (const cmd of [generated.command,generated.commandWindows].filter(Boolean)) {
      assert.ok(cmd.endsWith(' --activity-'+host));
    }
    assert.throws(() => handler('--activity','--activity'));
    assert.throws(() => handler('--activity-codex'));
    assert.throws(() => handler('--activity','--layered-codex'));
  }
  for (const mode of ['--task-codex','--layered-codex','--repair-checklist-codex']) {
    const cmd = hookConfig('codex',chm,state,mode,'--activity').hooks.UserPromptSubmit[0].hooks[0].command;
    assert.ok(cmd.endsWith(' '+mode+' --activity-codex'));
  }
});

test('activity sends only approved metadata via bounded stdin and accepts only a valid receipt',() => {
  let invocation;
  const id = recordActivity(chm,state,cwd,{...record,prompt:'hidden',items:[{...body,...card,level:'body'}]},
    (...args) => { invocation = args; return result({task:{task_id}}); });
  assert.equal(id,task_id);
  const [exe,args,opts] = invocation;
  assert.equal(exe,chm);
  assert.deepEqual(args,['--state-dir',state,'--json','memory','activity','record','--cwd',cwd]);
  assert.deepEqual(JSON.parse(opts.input),record);
  assert.ok(opts.timeout > 0 && opts.timeout <= 1500 && opts.maxBuffer > 0 && !opts.shell);
  assert.ok(!('OPENAI_API_KEY' in opts.env));
  for (const exec of [
    () => { throw Error('secret'); }, () => ({status:1,stderr:'secret'}),
    () => result({task:{task_id:'secret'}}), () => result({schema_version:2,task:{task_id}}),
  ]) assert.equal(recordActivity(chm,state,cwd,record,exec),undefined);
  let calls = 0;
  for (const invalid of [
    {...record,consumer:'fake'}, {...record,status:'private'}, {...record,items:[]},
    {...record,consumer:'claude',items:[{...source,level:'checklist'}]},
    {...record,items:[...record.items,...record.items]},
    {...record,items:[{...record.items[0],memory_id:'private'}]},
  ]) {
    recordActivity(chm,state,cwd,invalid,() => { calls++; });
  }
  assert.equal(calls,0);
});

test('only returned items are tracked, diagnostics stay outside context, failures keep the turn',() => {
  const run = (reply,consumer,receipt=result({task:{task_id}})) => {
    const events = [];
    const output = runHook({...event,consumer:'fake',activity:true},chm,state,(_exe,args,opts) => {
      if (args.includes('recall')) return reply;
      events.push(JSON.parse(opts.input));
      return receipt;
    },consumer);
    return {events,output};
  };
  const plain = run(ok(body));
  assert.deepEqual(plain.events,[]);
  const tracked = run(ok(body),'claude');
  assert.deepEqual(tracked.events,[{...record,consumer:'claude'}]);
  assert.ok(tracked.output.systemMessage.includes(task_id));
  assert.deepEqual(tracked.output.hookSpecificOutput,plain.output.hookSpecificOutput);
  const failed = run(ok(body),'claude',{status:1,stderr:'private'});
  assert.deepEqual(failed.output.hookSpecificOutput,plain.output.hookSpecificOutput);
  assert.doesNotMatch(failed.output.systemMessage,/private/);
  assert.deepEqual(run(ok(),'codex').events,[{consumer:'codex',status:'no-match',items:[]}]);
  const retained = {...card,ticket:'e'.repeat(32),memory_id:'f'.repeat(32)};
  const events = [];
  const exec = (_exe,args,opts) => {
    if (args.includes('--expand-codex')) return ok(body);
    if (args.includes('recall')) return ok(card,retained);
    events.push(JSON.parse(opts.input));
    return result({task:{task_id}});
  };
  runLayeredHook(event,chm,state,[retained.ticket],exec,undefined,'codex');
  assert.deepEqual(events,[{...record,items:[{...source,level:'hint'}]}]);
  const aliases = new Map([['复现','reproduce'],['测试','test'],['修复','fix']]);
  runTaskHook(event,chm,state,(_exe,args,opts) => args.includes('--layered-codex') ? ok(card)
    : exec(_exe,args,opts),aliases,'codex');
  assert.deepEqual(events[1],{...record,items:[{...source,level:'checklist'}]});
});
