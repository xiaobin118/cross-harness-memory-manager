// Independent first requests from real Codex sessions. No model evaluation.
import assert from 'node:assert/strict';
import {intentFixture} from './intent-fixture.mjs';
import {resolve} from 'node:path';
import {runLayeredHook} from '../../integrations/recall-clients/hook.mjs';
import {isolated} from './common.mjs';
import {inspectCodexHints} from './recall-clients.mjs';

const tasks = [
  ['repair','别讲 Self-Attention，直接修复 React Bug',['react']],
  ['opt-out','不要使用记忆，教我 Self-Attention',[]],
  ['teach','别修复 React Bug，改教我 Self-Attention',['math','style']],
  ['brief','简短讲解事件驱动架构',['queue']],
  ['calculation','17 + 23 = ?',[]],
];
let stage = 'setup';
async function probe({dir,env,project}) {
  assert.equal(process.argv.length,3);
  const chm = resolve(process.argv[2]);
  const {state,pins} = await intentFixture(chm,{dir,env,project});

  const rows = [];
  const versions = new Set();
  for (const [name,prompt,expected] of tasks) {
    stage = name;
    const {version,context,items} = await inspectCodexHints({
      chm,state,project,prompt,enabled:true,expected,
    });
    versions.add(version);
    assert.equal(items.length,expected.length);
    assert.doesNotMatch(context,/intentfixture|安装插件/);
    for (const [key,pin] of pins) {
      const wanted = expected.includes(key);
      for (const value of Object.values(pin)) assert.equal(context.includes(value),wanted);
      if (!wanted) continue;
      const item = items.find(i => i.memory_id === pin.memory_id);
      assert.equal(item.source_id,pin.source_id);
      assert.equal(item.hint,pin.hint);
      assert.equal(item.scope,'project');
      assert.equal(item.harness,'dsh');
      assert.equal(item.version,1);
      assert.match(item.ticket,/^[a-f0-9]{32}$/);
      assert.ok(!('body' in item));
    }
    // A missing hook or unavailable library is not a successful empty result.
    if (!expected.length) {
      const event = {hook_event_name:'UserPromptSubmit',cwd:project,prompt};
      assert.equal(runLayeredHook(event,chm,state).systemMessage,'CHM recall · no-match');
    }
    rows.push({task:name,verified_hints:expected});
  }
  assert.equal(versions.size,1);
  return {platform:process.platform,node:process.version,codex:[...versions][0],
    provider:'loopback mock',synthetic:true,first_requests:rows,model_task_success:null};
}

try {
  console.log(JSON.stringify(await isolated('intent-codex',probe),null,2));
} catch {
  // Assertions can contain the entire request. Emit only the failed stage.
  console.error(JSON.stringify({passed:false,stage}));
  process.exitCode = 1;
}
