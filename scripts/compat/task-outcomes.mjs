// Offline final-artifact evaluation. Only the judge sees expected/needed.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {isolated} from './common.mjs';
import {intentFixture,outcomeDetails as details} from './intent-fixture.mjs';
import {withLocalModel,sha256} from './local-model.mjs';
import {createTaskContext} from '../../integrations/recall-clients/task-context.mjs';
import {createTrustedSession} from '../../integrations/recall-clients/trusted-session.mjs';
import {tasks} from './evaluation/inputs.mjs';
import {arms,judge,summarize} from './evaluation/scoring.mjs';
import {artifactRequest} from './evaluation/request.mjs';

// Preserve the programmatic entry points used by existing callers.
export {tasks,judge,summarize,artifactRequest};

export async function execute(chm,{pins,state},{type,prompt},arm,ask) {
  const start = performance.now();
  const row = {arm,visible:[],expanded:null,actual:null,error:null,calls:0,
    prompt_tokens:0,completion_tokens:0,request_bytes:0,response_bytes:0};
  const references = [];
  function add(source,note) {
    const entry = [...pins].find(([,p]) => p.memory_id === source.memory_id);
    assert.ok(entry && entry[0] !== 'private');
    const [name,pin] = entry;
    assert.ok(source.source_id === pin.source_id && source.version === 1 && source.scope === 'project');
    assert.ok(note.hint === pin.hint);
    row.visible.push(name);
    references.push({hint:note.hint});
    if (note.body) attach(references.length-1,note.body);
  }
  function attach(index,body) {
    const name = row.visible[index];
    assert.equal(row.expanded,null);
    const prefix = 'intentfixture-'+name+' ';
    assert.ok(body === prefix+pins.get(name).hint+'。'+(details[name] ?? '')+'安装插件。');
    row.expanded = name;
    references[index].body = body.slice(prefix.length);
  }
  async function infer(choose) {
    const body = artifactRequest({type,prompt},references,choose);
    row.calls++;
    const reply = await ask(body);
    if (reply.error === 'timeout') {
      row.request_bytes += Buffer.byteLength(JSON.stringify(body));
      row.error = 'timeout';
      return null;
    }
    for (const key of ['prompt_tokens','completion_tokens','request_bytes','response_bytes']) {
      assert.ok(Number.isSafeInteger(reply[key]) && reply[key] >= 0);
      row[key] += reply[key];
    }
    if (reply.finish !== 'stop') { row.error = 'unfinished'; return null; }
    try { return JSON.parse(reply.content); }
    catch { row.error = 'invalid'; return null; }
  }

  if (arm === 'explicit') {
    const {status,references:notes,sources} = createTaskContext(chm,state)(prompt);
    assert.ok(['ok','no-match'].includes(status));
    sources.forEach((s,i) => add(s,notes[i]));
  } else if (arm !== 'off') {
    const session = createTrustedSession(chm,state);
    const {turn,items} = session.prepare(prompt);
    assert.ok(['ok','no-match'].includes(turn.status));
    for (const item of items) add(item,item);
    if (arm === 'model' && items.length) {
      const result = await infer(true);
      const n = result?.read;
      if (!Number.isInteger(n) || n < 0 || n > items.length) row.error ??= 'invalid';
      else if (n) {
        const answer = session.call({ticket:items[n-1].ticket});
        assert.ok(answer.success);
        attach(n-1,answer.material.body);
      }
    }
    session.reset();
  }
  if (!row.error) row.actual = await infer(false);
  row.ms = Math.round((performance.now()-start)*100)/100;
  return row;
}

async function run() {
  const args = process.argv.slice(2);
  const extra = args.at(-1) === '--extra';
  if (extra) args.pop();
  const audit = args.at(-1) === '--audit';
  if (audit) args.pop();
  assert.equal(args.length,audit ? 1 : 3);
  const [chm,exe,model] = args.map(p => resolve(p));
  const cases = await tasks(extra);
  if (audit) return isolated('outcome-audit',async paths => {
    const lab = await intentFixture(chm,paths,{details});
    const previous = process.cwd();
    const report = [];
    try {
      process.chdir(paths.project);
      for (const task of cases) {
        const row = await execute(chm,lab,task,'explicit',() => ({
          finish:'stop',content:'{}',prompt_tokens:0,completion_tokens:0,request_bytes:0,response_bytes:0,
        }));
        const {missing,unnecessary} = judge(task,row);
        const matched = !missing && !unnecessary && (task.needed
          ? row.visible.length === 1 && row.visible[0] === task.needed : row.visible.length === 0);
        report.push({id:task.id,visible:row.visible,expanded:row.expanded,matched});
      }
      if (report.some(row => !row.matched)) process.exitCode = 1;
      return {platform:process.platform,extra,matched:report.filter(r => r.matched).length,report};
    } finally {
      process.chdir(previous);
    }
  });
  const model_sha256 = await sha256(model);
  const server_sha256 = await sha256(exe);
  const rows = [];
  await isolated('outcomes',async paths => {
    const lab = await intentFixture(chm,paths,{details});
    await withLocalModel(paths,exe,model,async ask => {
      for (const [i,{id,type,prompt}] of cases.entries()) {
        const shift = i%arms.length;
        for (const arm of [...arms.slice(shift),...arms.slice(0,shift)]) {
          const row = await execute(chm,lab,{type,prompt},arm,ask);
          rows.push({id,...row});
        }
        console.error('Completed '+rows.length+' trials');
      }
    });
  });
  return {platform:process.platform,node:process.version,extra,model_sha256,server_sha256,
    summary:summarize(cases,rows),rows};
}

if (import.meta.main) {
  try { console.log(JSON.stringify(await run())); }
  catch {
    console.error('Outcome evaluation stopped');
    process.exitCode = 1;
  }
}
