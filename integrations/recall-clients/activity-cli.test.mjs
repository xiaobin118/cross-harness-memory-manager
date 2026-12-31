import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdir,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {isolated,run} from '../../scripts/compat/common.mjs';
import {apply} from '../recall-dsh/index.mjs';
import {hookConfig} from './configure.mjs';
import {localAbsolute} from './cli-transport.mjs';

const chm = process.env.CHM_ACTIVITY_CLI;
test('real CLI records consumption by configured host without storing task or body',
  {skip:!chm && 'Set CHM_ACTIVITY_CLI to an absolute CHM executable'},
  t => isolated('activity',async ({dir,project:cwd,env}) => {
    assert.ok(localAbsolute(chm));
    const state = join(dir,'state');
    const local = join(dir,'topics');
    const global = join(dir,'prefs');
    for (const path of [local,global,state]) await mkdir(path);
    await writeFile(join(local,'topic.md'),'orchard private local marker');
    await writeFile(join(global,'style.md'),'orchard approved global marker');
    async function cli(...args) {
      const out = await run(chm,['--state-dir',state,'--json','memory',...args],{env,cwd});
      assert.equal(out.code,0,out.stderr);
      return JSON.parse(out.stdout);
    }
    for (const [name,path] of [['demo',local],['prefs',global]]) {
      await cli('root','add','--project',name,'--harness','dsh','--path',path);
    }
    await cli('scan');
    const [{memory_id}] = (await cli('search','approved','--project','prefs')).memories;
    await writeFile(join(state,'recall.json'),JSON.stringify({
      schema_version:1,projects:[{cwd,project:'demo'}],global:[{project:'prefs',memory_id,version:1}],
    }));
    const list = async project => (await cli('activity','list','--project',project)).items;
    const event = {hook_event_name:'UserPromptSubmit',cwd,prompt:'orchard',consumer:'untrusted'};
    async function hook(host) {
      const script = fileURLToPath(new URL('./hook.mjs',import.meta.url));
      const flags = [];
      if (host) {
        const handler = hookConfig(host,chm,state,'--activity').hooks.UserPromptSubmit[0].hooks[0];
        flags.push((handler.commandWindows ?? handler.command).split(' ').at(-1));
      }
      const reply = await run(process.execPath,[script,chm,state,...flags],{env,cwd,input:JSON.stringify(event)});
      assert.equal(reply.code,0);
      return JSON.parse(reply.stdout);
    }
    const plain = await hook();
    assert.deepEqual(await list('demo'),[]);
    const ids = new Set();
    for (const host of ['claude','codex']) {
      const tracked = await hook(host);
      assert.deepEqual(tracked.hookSpecificOutput,plain.hookSpecificOutput);
      ids.add(tracked.systemMessage.match(/[0-9a-f]{32}$/)[0]);
    }
    const log = t.mock.method(console,'error',() => {});
    let preStep;
    apply({on:(_,fn) => { preStep = fn; }},{enabled:true,activity:true,chm,state});
    const payload = {agent:{session:{header:{cwd}}},step:1,signal:new AbortController().signal};
    const task = {role:'user',content:[{type:'text',text:event.prompt}]};
    const decision = await preStep(payload,async () => ({kind:'enter',messages:[task]}));
    assert.match(decision.messages[1].content[0].text,/private local marker/);
    ids.add(log.mock.calls.at(-1).arguments[0].match(/[0-9a-f]{32}$/)[0]);
    const tasks = await list('demo');
    assert.deepEqual(tasks.map(t => t.consumer).sort(),['claude','codex','dsh']);
    assert.deepEqual(new Set(tasks.map(t => t.task_id)),ids);
    assert.doesNotMatch(JSON.stringify(tasks),/orchard|private|approved|untrusted/);
    for (const task of tasks) {
      assert.deepEqual(task.items.map(i => i.scope).sort(),['global','project']);
      assert.ok(task.items.every(i => i.level === 'body' && i.harness === 'dsh'));
    }
    assert.deepEqual(await list('prefs'),[]);
    event.prompt = 'qwertyasdf';
    assert.match((await hook('codex')).systemMessage,/no-match.*[0-9a-f]{32}$/);
    assert.equal((await list('demo')).length,4);
    assert.deepEqual((await cli('evidence','list','--project','demo')).items,[]);
  }));
