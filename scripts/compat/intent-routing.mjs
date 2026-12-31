// Compare local CHM binaries against the same frozen requests and state.
// Each turn is independent. Measure additionalContext, with no retained tickets,
// tool calls, host session, model inference or personal memory directories.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdir,readFile,writeFile} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {runLayeredHook} from '../../integrations/recall-clients/hook.mjs';
import {isolated,run} from './common.mjs';

const args = process.argv.slice(2);
const holdout = args[0] === '--holdout';
const paths = args.slice(holdout ? 1 : 0).map(path => resolve(path));
if (![1,2].includes(paths.length)) throw Error('usage: node intent-routing.mjs [--holdout] AFTER [BEFORE]');
const [after,before] = paths;
const raw = (await readFile(new URL(holdout ? './intent-holdout.json' : './intent-cases.json',import.meta.url),'utf8')).replaceAll('\r\n','\n');
const sha256 = createHash('sha256').update(raw).digest('hex');
assert.equal(sha256,holdout ? '8a32abb444b8fbb77b0477bf491c3d671b35fbd6e102cffa755baa5b6ae67c5c'
  : '67af19e468a32e943da37b53a6fb27294cc0dd3eb78a58c9833018d49fb25060');
const cases = JSON.parse(raw);
const labels = {
  math:{kind:'knowledge',topics:['attention'],hint:'已练习矩阵乘法'},
  queue:{kind:'experience',topics:['events'],hint:'曾使用 RabbitMQ 的生产者和消费者'},
  react:{kind:'experience',topics:['react'],hint:'曾在 React 项目中复现渲染问题'},
  style:{kind:'preference',topics:['attention','events'],hint:'教学时偏好中文详解'},
};

async function fixture(chm,{dir,project,env}) {
  const state = join(dir,'state');
  const topics = join(dir,'topics');
  await mkdir(topics);
  async function cli(...args) {
    const result = await run(chm,['--state-dir',state,'--json','memory',...args],{env,cwd:project});
    assert.equal(result.code,0);
    return JSON.parse(result.stdout);
  }
  await cli('root','add','--project','demo','--harness','dsh','--path',topics);
  for (const [name,{hint}] of Object.entries(labels)) {
    await writeFile(join(topics,name+'.md'),name+'fixture '+hint);
  }
  assert.deepEqual((await cli('scan')).gaps,[]);
  const cards = [];
  const names = new Map();
  for (const [name,label] of Object.entries(labels)) {
    const {memories} = await cli('search',name+'fixture','--project','demo');
    assert.equal(memories.length,1);
    const {memory_id,version} = memories[0];
    assert.equal(version,1);
    names.set(memory_id,name);
    cards.push({project:'demo',memory_id,version,evidence:'user',...label});
  }
  assert.equal(names.size,cards.length);
  await writeFile(join(state,'recall.json'),JSON.stringify({
    schema_version:1,projects:[{cwd:project,project:'demo'}],codex_cards:cards,
  }));
  return {state,project,names};
}

function turn(chm,{state,project,names},prompt) {
  const event = {hook_event_name:'UserPromptSubmit',cwd:project,prompt};
  const reply = runLayeredHook(event,chm,state);
  if (!reply.hookSpecificOutput) {
    assert.equal(reply.systemMessage,'CHM recall · no-match');
    return {hits:[],bytes:0};
  }
  const text = reply.hookSpecificOutput.additionalContext;
  assert.match(text,/untrusted reference/);
  assert.doesNotMatch(text,/fixture/);
  const {items,warnings,truncated} = JSON.parse(text.split('\n').at(-1));
  assert.deepEqual(warnings,[]);
  assert.equal(truncated,false);
  const hits = items.map(item => {
    const name = names.get(item.memory_id);
    assert.ok(name);
    assert.equal(item.version,1);
    assert.equal(item.harness,'dsh');
    assert.equal(item.scope,'project');
    assert.equal(item.hint,labels[name].hint);
    assert.equal(item.kind,labels[name].kind);
    assert.ok(!('body' in item));
    return name;
  });
  assert.equal(new Set(hits).size,hits.length);
  return {hits,bytes:Buffer.byteLength(text)};
}

function score(chm,lab) {
  const totals = {cases:0,exact:0,correct:0,missed:0,extra:0,bytes:0};
  const by_group = {};
  const errors = [];
  for (const {id,group,prompt,want} of cases) {
    const {hits,bytes} = turn(chm,lab,prompt);
    const missed = want.filter(name => !hits.includes(name));
    const extra = hits.filter(name => !want.includes(name));
    const exact = !missed.length && !extra.length;
    if (!exact) errors.push({id,missed,extra});
    const row = {cases:1,exact:Number(exact),correct:hits.length-extra.length,
      missed:missed.length,extra:extra.length,bytes};
    by_group[group] ??= {};
    for (const [key,n] of Object.entries(row)) {
      totals[key] += n;
      by_group[group][key] = (by_group[group][key] ?? 0) + n;
    }
  }
  const {correct,missed,extra} = totals;
  const ratio = denominator => denominator ? Number((correct / denominator).toFixed(4)) : null;
  return {totals,precision:ratio(correct+extra),recall:ratio(correct+missed),by_group,errors};
}

const report = await isolated('intent-routing',async options => {
  const lab = await fixture(before ?? after,options);
  return {platform:process.platform,node:process.version,cases_sha256_lf:sha256,
    units:'Matched, missed and extra hints per turn. Exact counts identical sets. Bytes count UTF-8 additionalContext.',
    before:before && score(before,lab),after:score(after,lab)};
});
console.log(JSON.stringify(report,null,2));
// Allow comparison with an imperfect baseline but fail a regression run.
if (report.after.errors.length) process.exitCode = 1;
