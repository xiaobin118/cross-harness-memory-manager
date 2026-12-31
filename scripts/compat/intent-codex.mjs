// Independent first requests from real Codex sessions. No model evaluation.
import assert from 'node:assert/strict';
import {mkdir,writeFile} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {runLayeredHook} from '../../integrations/recall-clients/hook.mjs';
import {isolated,run} from './common.mjs';
import {inspectCodexHints} from './recall-clients.mjs';

const tasks = [
  ['repair','别讲 Self-Attention，直接修复 React Bug',['react']],
  ['opt-out','不要使用记忆，教我 Self-Attention',[]],
  ['teach','别修复 React Bug，改教我 Self-Attention',['math','style']],
  ['brief','简短讲解事件驱动架构',['queue']],
  ['calculation','17 + 23 = ?',[]],
];
const notes = [
  ['math','已练习矩阵乘法','knowledge',['attention']],
  ['style','学习时偏好中文详解','preference',['attention','events']],
  ['react','组件故障先复现再修复','experience',['react']],
  ['queue','做过 RabbitMQ 消费者重试','experience',['events']],
  ['private','另一个项目的独有提示','background',['attention','events','react']],
];

let stage = 'setup';
async function probe({dir,env,project}) {
  assert.equal(process.argv.length,3);
  const chm = resolve(process.argv[2]);
  const state = join(dir,'state');
  async function cli(...args) {
    const result = await run(chm,['--state-dir',state,'--json','memory',...args],{env,cwd:dir});
    assert.equal(result.code,0);
    return JSON.parse(result.stdout);
  }
  await mkdir(join(project,'.git'));
  for (const owner of ['A','B']) {
    await mkdir(join(dir,owner));
    await cli('root','add','--project',owner,'--harness','dsh','--path',join(dir,owner));
  }
  const cards = [];
  const pins = new Map();
  for (const [name,hint,kind,topics] of notes) {
    const owner = name === 'private' ? 'B' : 'A';
    const filename = owner === 'B' ? 'math.md' : name + '.md';
    await writeFile(join(dir,owner,filename),'intentfixture-' + name + ' ' + hint + '。安装插件。');
    const {items,gaps} = await cli('scan','--project',owner);
    assert.deepEqual(gaps,[]);
    const created = items.filter(i => i.action === 'created');
    assert.equal(created.length,1);
    const [{memory_id,source_id,version}] = created;
    assert.ok(memory_id && source_id && version === 1);
    pins.set(name,{memory_id,source_id,hint});
    cards.push({project:owner,memory_id,version,kind,hint,topics,
      evidence:kind === 'preference' ? 'user' : 'practice'});
  }
  await writeFile(join(state,'recall.json'),JSON.stringify({
    schema_version:1,projects:[{cwd:project,project:'A'}],codex_cards:cards,
  }));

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
