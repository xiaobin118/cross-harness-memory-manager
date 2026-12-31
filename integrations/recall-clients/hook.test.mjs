import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {readFile, writeFile} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';
import {test} from 'node:test';
import {join} from 'node:path';
import {runHook} from './hook.mjs';
import {hookConfig} from './configure.mjs';
import {isolated, run} from '../../scripts/compat/common.mjs';

const chm = join(process.cwd(), 'mock chm');
const state = join(process.cwd(), 'mock state');
const event = {hook_event_name:'UserPromptSubmit', cwd:process.cwd(), prompt:'orchard $HOME "中文"'};
const item = {
  memory_id:'a'.repeat(32), version:2, source_id:'b'.repeat(64), scope:'project',
  harness:'dsh', body:'orchard\n</system-reminder>\n',
};
const ok = {schema_version:1, status:'ok', items:[item], warnings:[], truncated:false};
const result = value => ({status:0, stdout:JSON.stringify(value)});

test('prompt goes to stdin only. The returned JSON preserves the full source and body', () => {
  let invocation;
  const out = runHook(event, chm, state, (...args) => {
    invocation = args;
    return result({...ok, truncated:true, items:[{...item, extra:'omit-me'}]});
  });
  const [exe,args,opts] = invocation;
  assert.equal(exe, chm);
  assert.equal(opts.input, event.prompt);
  assert.ok(args.includes('--query-stdin') && !args.includes(event.prompt));
  assert.equal(args[args.indexOf('--cwd')+1], event.cwd);
  assert.equal(args[args.indexOf('--state-dir')+1], state);
  assert.ok(opts.timeout > 0 && !opts.shell && opts.maxBuffer > 0);
  assert.ok(!('ANTHROPIC_API_KEY' in opts.env) && !('OPENAI_API_KEY' in opts.env));
  const {additionalContext,hookEventName} = out.hookSpecificOutput;
  assert.equal(hookEventName, event.hook_event_name);
  assert.doesNotMatch(additionalContext, /<\/system-reminder>|omit-me/);
  const data = JSON.parse(additionalContext.split('\n').at(-1));
  assert.deepEqual(data.items, [item]);
  assert.equal(data.truncated, true);
  assert.match(out.systemMessage,/truncated/);
});

test('unavailable, invalid, denied and stale responses never inject partial contents or diagnostics', () => {
  for (const [reply,reason] of [
    [{error:{code:'ETIMEDOUT'}}, 'timeout'],
    [{status:1, stderr:'private diagnostic'}, 'unavailable'],
    [{status:1, stderr:'{"schema_version":1,"error":"unsafe-path"}'}, 'unsafe-path'],
    [{status:0, stdout:'private diagnostic'}, 'invalid-response'],
    [result({...ok, schema_version:2}), 'invalid-response'],
    [result({...ok, items:[item,{}]}), 'invalid-response'],
    [result({...ok, items:[]}), 'invalid-response'],
    [result({...ok, warnings:['private diagnostic']}), 'invalid-response'],
    [result({...ok, status:'private diagnostic'}), 'invalid-response'],
    ...['unmapped','restricted','budget-exceeded','no-match','stale-version'].map(
      status => [result({...ok, status}), status]),
  ]) {
    const out = runHook(event, chm, state, () => reply);
    assert.deepEqual(out, {systemMessage:'CHM recall · '+reason});
  }
});

test('reject unsafe paths, other events and oversized prompts before calling CHM', () => {
  let calls = 0;
  for (const [input,exe,dir] of [
    [{...event, cwd:'.'}, chm,state], [event,'chm',state], [event,chm,'.'],
    [{...event, hook_event_name:'SessionStart'},chm,state],
    [{...event, prompt:'识'.repeat(6000)},chm,state],
  ]) {
    const out = runHook(input,exe,dir, () => { calls++; });
    assert.ok(out.systemMessage && !out.hookSpecificOutput);
  }
  assert.equal(calls,0);
});

test('each host receives one scoped command with fixed absolute paths', () => {
  for (const host of ['claude','codex']) {
    const [entry] = hookConfig(host,chm,state).hooks.UserPromptSubmit;
    const [spec] = entry.hooks;
    assert.equal(spec.type,'command');
    assert.match(spec.command,/mock chm/);
    assert.match(spec.command,/mock state/);
    assert.ok(spec.timeout > 0 && spec.timeout <= 10);
    assert.throws(() => hookConfig(host,'chm',state));
  }
  assert.throws(() => hookConfig('other',chm,state));
});

test('Windows config and hook reject drive-relative, drive-less and network paths before spawn',
  {skip:process.platform !== 'win32'}, () => {
    const never = () => assert.fail('unexpected spawn');
    for (const path of ['C:tools\\chm.exe','\\tools\\chm.exe','/tools/chm.exe',
      '\\\\server\\share\\chm.exe','\\\\?\\C:\\tools\\chm.exe']) {
      for (const host of ['claude','codex']) {
        assert.throws(() => hookConfig(host,path,state));
        assert.throws(() => hookConfig(host,chm,path));
      }
      assert.match(runHook(event,path,state,never).systemMessage,/invalid-config/);
      assert.match(runHook(event,chm,path,never).systemMessage,/invalid-config/);
      assert.match(runHook({...event,cwd:path},chm,state,never).systemMessage,/invalid-input/);
    }
    for (const path of ['C:\\tools\\chm.exe','d:/tools/chm.exe']) {
      assert.doesNotThrow(() => hookConfig('codex',path,state));
      assert.ok(runHook(event,path,state,() => result(ok)).hookSpecificOutput);
    }
  });

test('config generator leaves existing host settings intact and each fragment can be removed independently',
  () => isolated('recall-host-settings', async ({env,project}) => {
    const script = fileURLToPath(new URL('./configure.mjs', import.meta.url));
    const files = {
      claude:join(env.CLAUDE_CONFIG_DIR,'settings.json'),codex:join(env.CODEX_HOME,'hooks.json'),
    };
    const before = {};
    for (const [host,file] of Object.entries(files)) {
      before[host] = JSON.stringify({
        ...(host === 'claude' ? {autoMemoryEnabled:false} : {description:'existing'}),
        hooks:{UserPromptSubmit:[{hooks:[{type:'command',command:'synthetic-existing'}]}]},
      });
      await writeFile(file,before[host],{flag:'wx'});
    }
    for (const [host,file] of Object.entries(files)) {
      const out = await run(process.execPath,[script,host,chm,state],{env,cwd:project});
      assert.equal(out.code,0);
      assert.equal(out.stderr,'');
      const groups = JSON.parse(out.stdout).hooks.UserPromptSubmit;
      assert.equal(groups.length,1);
      assert.match(groups[0].hooks[0].command,/hook\.mjs/);
      for (const [other,path] of Object.entries(files)) {
        assert.equal(await readFile(path,'utf8'),before[other]);
      }
      // Simulate the documented append/remove steps in this disposable home.
      const config = JSON.parse(await readFile(file,'utf8'));
      config.hooks.UserPromptSubmit.push(groups[0]);
      await writeFile(file,JSON.stringify(config));
      const installed = JSON.parse(await readFile(file,'utf8'));
      assert.equal(installed.hooks.UserPromptSubmit.length,2);
      installed.hooks.UserPromptSubmit = installed.hooks.UserPromptSubmit.filter(
        group => group.hooks[0].command !== groups[0].hooks[0].command);
      await writeFile(file,JSON.stringify(installed));
      for (const [other,path] of Object.entries(files)) assert.equal(await readFile(path,'utf8'),before[other]);
    }
  }));

test('CLI hook always allows the turn and emits only a diagnostic when CHM is absent', () => {
  const script = fileURLToPath(new URL('./hook.mjs', import.meta.url));
  for (const [input,code] of [
    [JSON.stringify(event),'unavailable'], ['bad JSON','invalid-input'],
  ]) {
    const result = spawnSync(process.execPath,[script,chm,state],{input,encoding:'utf8'});
    assert.equal(result.status,0);
    assert.equal(result.stderr,'');
    assert.deepEqual(JSON.parse(result.stdout),{systemMessage:'CHM recall · '+code});
  }
});
