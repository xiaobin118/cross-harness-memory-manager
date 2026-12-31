// Real ephemeral Codex threads with a loopback provider. Check delivery only.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {isolated} from './common.mjs';
import {intentFixture,outcomeDetails} from './intent-fixture.mjs';
import {inspectCodexHints} from './recall-clients.mjs';
import {cases} from './evaluation/inputs.mjs';

async function probe(paths) {
  assert.equal(process.argv.length,3);
  const chm = resolve(process.argv[2]);
  const {project} = paths;
  const {state,pins} = await intentFixture(chm,paths,{details:outcomeDetails});
  const tasks = await cases();
  const versions = new Set(),rows = [];
  for (const id of ['o09','o10','x05','s07','s05']) {
    const {mode,prompt,expected} = tasks.find(t => t.id === id);
    const wanted = mode === 'override' ? [] : [{kind:'experience',hint:pins.get('react').hint,
      ...(mode === 'copy' ? {steps:expected.steps} : {})}];
    const {version,context,items} = await inspectCodexHints({
      chm,state,project,prompt,enabled:true,mode:'--repair-checklist-codex',expected:wanted,
    });
    assert.deepEqual(items,wanted);
    assert.doesNotMatch(context,/intentfixture-|安装插件|上次检查单：/);
    for (const {memory_id,source_id} of pins.values()) {
      assert.ok(!context.includes(memory_id) && !context.includes(source_id));
    }
    versions.add(version);
    rows.push({id,mode,steps:items[0]?.steps ?? null});
  }
  assert.equal(versions.size,1);
  return {platform:process.platform,codex:[...versions][0],provider:'scripted loopback',
    model_task_success:null,rows};
}

try {
  console.log(JSON.stringify(await isolated('sequence-codex',probe),null,2));
} catch {
  console.error('Checklist delivery check failed');
  process.exitCode = 1;
}
