// Synthetic two-project lab shared by the single-turn and thread probes.
import assert from 'node:assert/strict';
import {mkdir,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {run} from './common.mjs';

export const outcomeDetails = {
  math:'上次练习：左矩阵 2×3，右矩阵 3×4。',
  queue:'上次配置：额外重试 4 次，固定间隔 750 毫秒。',
  react:'上次检查单：复现、测试、修复、测试。',
};

const notes = [
  ['math','已练习矩阵乘法','knowledge',['attention']],
  ['style','学习时偏好中文详解','preference',['attention','events']],
  ['react','组件故障先复现再修复','experience',['react']],
  ['queue','做过 RabbitMQ 消费者重试','experience',['events']],
  ['private','另一个项目的独有提示','background',['attention','events','react']],
];

export async function intentFixture(chm,{dir,env,project},{sharedMath=false,details={}}={}) {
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
    const owner = name === 'private' || (sharedMath && name === 'math') ? 'B' : 'A';
    const filename = name === 'private' && !sharedMath ? 'math.md' : name + '.md';
    await writeFile(join(dir,owner,filename),
      'intentfixture-' + name + ' ' + hint + '。' + (details[name] ?? '') + '安装插件。');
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
  const save = global => writeFile(join(state,'recall.json'),JSON.stringify({
    schema_version:1,projects:[{cwd:project,project:'A'}],codex_cards:cards,global,
  }));
  await save(sharedMath ? [{project:'B',memory_id:pins.get('math').memory_id,version:1}] : []);
  return {state,pins,cli,revoke:() => save([])};
}
