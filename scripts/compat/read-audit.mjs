// Replay the M20 source decisions against today's CLI. No new model inference.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {resolve} from 'node:path';
import {createTaskContext} from '../../integrations/recall-clients/task-context.mjs';
import {isolated} from './common.mjs';
import {intentFixture} from './intent-fixture.mjs';

const load = async file => JSON.parse(await readFile(new URL(file,import.meta.url),'utf8'));
async function audit(paths) {
  assert.equal(process.argv.length,3);
  const tasks = await load('./holdout.json');
  const previous = await load('../../docs/model-select-windows.json');
  const prior = previous.rows.filter(r => r.arm === 'on_demand');
  assert.equal(prior.length,tasks.length);
  const chm = resolve(process.argv[2]);
  const {state,pins} = await intentFixture(chm,paths,{details:{
    math:'上次练习使用 2×3 和 3×4 矩阵。',react:'项目使用 React。',
  }});
  const cwd = process.cwd();
  try {
    process.chdir(paths.project);
    const prepare = createTaskContext(chm,state);
    const pairs = tasks.map(({id,prompt,expected}) => {
      const before = prior.find(r => r.id === id);
      assert.deepEqual(before.expected,expected);
      // Only the two dimension questions require facts absent from the hints.
      const needed = expected.includes('2×3') ? 'math' : null;
      const {sources,status} = prepare(prompt);
      assert.ok(['ok','no-match'].includes(status));
      const visible = sources.map(s => [...pins].find(([,p]) => p.memory_id === s.memory_id)[0]);
      assert.deepEqual(visible,before.visible);
      const index = sources.findIndex(s => s.expanded);
      assert.ok(sources.filter(s => s.expanded).length <= 1);
      return {id,needed,model:before.expanded ?? null,explicit:visible[index] ?? null};
    });
    const stats = key => ({
      reads:pairs.filter(r => r[key]).length,
      unnecessary:pairs.filter(r => r[key] && r[key] !== r.needed).length,
      missed:pairs.filter(r => r.needed && r[key] !== r.needed).length,
    });
    return {platform:process.platform,model:stats('model'),explicit:stats('explicit'),pairs};
  } finally {
    process.chdir(cwd);
  }
}

try {
  const report = await isolated('decision-replay',audit);
  console.log(JSON.stringify(report));
  if (report.explicit.missed || report.explicit.unnecessary) process.exitCode = 1;
} catch {
  console.error('Decision replay failed');
  process.exitCode = 1;
}
