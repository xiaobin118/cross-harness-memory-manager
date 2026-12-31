// Inspect first requests only. A loopback stub completes each independent
// Codex turn without invoking tools or making any model judgement.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {resolve} from 'node:path';
import {runLayeredHook} from '../../integrations/recall-clients/hook.mjs';
import {isolated} from './common.mjs';
import {intentFixture,outcomeDetails as details} from './intent-fixture.mjs';
import {inspectCodexHints} from './recall-clients.mjs';

const kinds = {math:'knowledge',style:'preference',react:'experience',queue:'experience'};
let stage = 'setup';

async function probe(paths) {
  assert.equal(process.argv.length,3);
  const chm = resolve(process.argv[2]);
  const {project} = paths;
  const {state,pins} = await intentFixture(chm,paths,{details});
  const outcomes = JSON.parse(await readFile(new URL('./outcomes.json',import.meta.url),'utf8'));
  const task = id => outcomes.find(row => row.id === id).prompt;
  const tasks = [
    ['lesson','教我 Self-Attention',['math','style']],
    ['repair','直接修复 React Bug，简短汇报',['react']],
    ['o01',task('o01'),['math'],'math'],
    ['o05',task('o05'),['queue'],'queue'],
    ['disabled','不要使用记忆，教我 Self-Attention',[]],
    ['o03',task('o03'),[]],
  ];
  const versions = new Set();
  const rows = [];
  for (const [name,prompt,expected,expanded=null] of tasks) {
    stage = name;
    // Collect the real local ticket values for leak checks. A missing
    // executable or unmapped fixture must not count as a correct empty result.
    const event = {hook_event_name:'UserPromptSubmit',cwd:project,prompt};
    const control = runLayeredHook(event,chm,state);
    const data = control.hookSpecificOutput?.additionalContext;
    if (!expected.length) assert.equal(control.systemMessage,'CHM recall · no-match');
    const local = data ? JSON.parse(data.split('\n').at(-1)).items : [];
    assert.equal(local.length,expected.length);
    const {version,context,items} = await inspectCodexHints({
      chm,state,project,prompt,enabled:true,expected,mode:'--task-codex',
    });
    versions.add(version);
    assert.equal(items.length,expected.length);
    assert.doesNotMatch(context,/\b(?:memory_id|source_id|ticket)\b/);
    for (const {ticket} of local) assert.ok(!context.includes(ticket));
    for (const [key,{memory_id,source_id,hint}] of pins) {
      const visible = expected.includes(key);
      assert.ok(!context.includes(memory_id) && !context.includes(source_id));
      assert.equal(context.includes(hint),visible);
      assert.equal(context.includes('intentfixture-'+key),key === expanded);
      if (details[key]) assert.equal(context.includes(details[key]),key === expanded);
      if (!visible) continue;
      assert.ok(local.some(i => i.memory_id === memory_id && i.source_id === source_id));
      const note = {kind:kinds[key],hint};
      if (key === expanded) note.body = 'intentfixture-'+key+' '+hint+'。'+details[key]+'安装插件。';
      assert.deepEqual(items.find(i => i.hint === hint),note);
    }
    assert.equal(context.includes('安装插件'),!!expanded);
    assert.equal(context.includes('CHM recall.'),!!expected.length);
    rows.push({task:name,hints:expected,expanded});
  }
  assert.equal(versions.size,1);
  return {platform:process.platform,node:process.version,codex:[...versions][0],
    provider:'loopback mock',synthetic:true,first_requests:rows,model_task_success:null};
}

try {
  console.log(JSON.stringify(await isolated('task-codex',probe),null,2));
} catch {
  // Never relay a request, path, ticket or memory through assertion errors.
  console.error(JSON.stringify({stage,passed:false}));
  process.exitCode = 1;
}
