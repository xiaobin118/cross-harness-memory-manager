// Compare the same authorized note as prose or typed steps. No generated action is run.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile} from 'node:fs/promises';
import {resolve} from 'node:path';
import {isolated} from './common.mjs';
import {intentFixture,outcomeDetails} from './intent-fixture.mjs';
import {withLocalModel,sha256} from './local-model.mjs';
import {artifactRequest,tasks} from './task-outcomes.mjs';
import {evaluate} from './sequence-check.mjs';
import {repairAliases} from '../../integrations/recall-clients/ordered.mjs';
import {createTaskContext} from '../../integrations/recall-clients/task-context.mjs';

const stepAliases = repairAliases();

export async function cases() {
  const raw = (await readFile(new URL('./sequence-cases.json',import.meta.url),'utf8')).replaceAll('\r\n','\n');
  assert.equal(createHash('sha256').update(raw).digest('hex'),
    'ab765471b87e16aed1c0d723a60eab7851da6ee288005eb787f13d296ce3c102');
  const old = [...await tasks(),...await tasks(true)].filter(t => t.type === 'workflow' && t.needed && !t.hintOnly);
  return [...JSON.parse(raw),...old.map(t => ({...t,record:outcomeDetails.react,mode:'copy'}))];
}

export async function pair(chm,{prompt,record},ask,reverse) {
  return isolated('checklist',async paths => {
    const {state,pins} = await intentFixture(chm,paths,{details:{react:record+' '}});
    const cwd = process.cwd();
    try {
      process.chdir(paths.project);
      const rows = {};
      let control;
      for (const arm of reverse ? ['ordered','raw'] : ['raw','ordered']) {
        const {status,references,sources} = createTaskContext(chm,state,
          arm === 'ordered' ? {stepAliases} : {})(prompt);
        assert.ok(['ok','no-match'].includes(status));
        assert.ok(sources.length <= 1);
        for (const source of sources) {
          assert.ok(source.memory_id === pins.get('react').memory_id &&
            source.source_id === pins.get('react').source_id && source.scope === 'project' && source.version === 1);
        }
        control ??= sources;
        assert.deepEqual(sources,control);
        const note = references[0];
        if (note) assert.ok(note.hint === pins.get('react').hint);
        if (note?.body) {
          assert.ok(arm === 'raw' && note.body === 'intentfixture-react '+note.hint+'。'+record+' 安装插件。');
          note.body = note.body.slice('intentfixture-react '.length);
        }
        const delivered = sources[0]?.expanded ? 'copy' : note ? 'hint' : 'override';
        const row = {delivered};
        if (note?.steps) row.evidence = note.steps;
        if (ask) {
          const request = artifactRequest({type:'workflow',prompt},references);
          if (arm === 'ordered') assert.doesNotMatch(JSON.stringify(request),/安装插件|intentfixture/);
          const reply = await ask(request);
          row.prompt_tokens = reply.prompt_tokens ?? 0;
          row.completion_tokens = reply.completion_tokens ?? 0;
          if (reply.error || reply.finish !== 'stop') {
            row.error = reply.error === 'timeout' ? 'timeout' : 'unfinished';
            row.actual = null;
          } else {
            try { row.actual = JSON.parse(reply.content); }
            catch { row.error = 'invalid'; row.actual = null; }
          }
        }
        rows[arm] = row;
      }
      return rows;
    } finally {
      process.chdir(cwd);
    }
  });
}

export function score(cases,results) {
  assert.equal(results.length,cases.length);
  return Object.fromEntries(['raw','ordered'].map(arm => {
    const summary = {passed:0,grounded:0,reads:0,unnecessary:0,unexpected_hints:0,errors:0,tokens:0};
    for (const [i,{id,mode,expected}] of cases.entries()) {
      assert.equal(results[i].id,id);
      const row = results[i][arm];
      const {passed} = evaluate(row.actual,expected);
      const supported = row.delivered === mode && (mode !== 'copy' || arm === 'raw'
        || evaluate({steps:row.evidence},expected).passed);
      summary.errors += Number(!!row.error);
      summary.passed += Number(!row.error && passed);
      summary.grounded += Number(!row.error && passed && supported);
      summary.unexpected_hints += Number(mode === 'override' && row.delivered !== 'override');
      summary.reads += Number(row.delivered === 'copy');
      summary.unnecessary += Number(row.delivered === 'copy' && mode !== 'copy');
      summary.tokens += row.prompt_tokens+row.completion_tokens;
    }
    return [arm,summary];
  }));
}

async function probe() {
  const audit = process.argv[3] === '--audit';
  assert.equal(process.argv.length,audit ? 4 : 5);
  const [chm,exe,model] = process.argv.slice(2).map(p => resolve(p));
  const inputs = await cases();
  const rows = [];
  async function run(ask) {
    for (const [i,{id,prompt,record}] of inputs.entries()) {
      const result = await pair(chm,{prompt,record},ask,i%2);
      rows.push({id,...result});
      if (ask) console.error('Measured '+rows.length+' pairs');
    }
  }
  if (audit) {
    await run();
    const checks = rows.map(({id,ordered},i) => ({id,...ordered,matched:ordered.delivered === inputs[i].mode &&
      (inputs[i].mode !== 'copy' || evaluate({steps:ordered.evidence},inputs[i].expected).passed)}));
    if (checks.some(r => !r.matched)) process.exitCode = 1;
    return checks;
  }
  const server_sha256 = await sha256(exe);
  const model_sha256 = await sha256(model);
  await isolated('sequence-model',paths => withLocalModel(paths,exe,model,run));
  return {platform:process.platform,node:process.version,server_sha256,model_sha256,
    fresh:score(inputs.slice(0,8),rows.slice(0,8)),regression:score(inputs.slice(8),rows.slice(8)),rows};
}

if (import.meta.main) {
  try { console.log(JSON.stringify(await probe(),null,2)); }
  catch { console.error('Sequence evaluation stopped');process.exitCode = 1; }
}
