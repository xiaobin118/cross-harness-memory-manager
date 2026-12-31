import assert from 'node:assert/strict';
import {test} from 'node:test';
import {summarize} from './plan-score.mjs';

function trial(repeat = 0, id = 'lesson') {
  return ['off','full','hints','on_demand'].map(arm => ({
    id,repeat,arm,actual:['math','style'],expected:['math','style'],supported:['math','style'],
    error:null,ms:10,reads:0,prompt_tokens:20,completion_tokens:4,request_bytes:70,response_bytes:12,
  }));
}

test('match by task and repeat, not by order or pooled baseline successes', () => {
  const a = trial(), b = trial(1), c = trial(0,'repair');
  a[0].actual = [];
  a[1].actual = ['style','math','math'];
  b[1].actual = ['style'];
  c[0].actual = [];
  const report = summarize([...b,...c,...a].reverse());
  assert.equal(report.off.passed,1);
  assert.equal(report.off.rescued,0);
  assert.equal(report.off.regressed,0);
  assert.equal(report.full.passed,2);
  assert.equal(report.full.rescued,2);
  assert.equal(report.full.regressed,1);
  assert.equal(report.full.net_pp,33.33);
  assert.equal(report.full.missed,1);
});

test('separate unsupported guesses from wrong additions and missing labels', () => {
  const rows = trial();
  rows[1].actual = ['math','wrong','wrong','invented'];
  rows[1].supported = ['wrong'];
  rows[2].supported = [];
  const {full,hints} = summarize(rows);
  assert.equal(full.passed,0);
  assert.equal(full.unsupported,2);
  assert.equal(full.wrong_additions,2);
  assert.equal(full.missed,1);
  assert.equal(hints.passed,1);
  assert.equal(hints.unsupported,2);
  assert.equal(hints.wrong_additions,0);
  assert.equal(hints.missed,0);
});

test('count errors and timeouts even with matching labels, include all observed costs', () => {
  const rows = Array.from({length:20},(_,i) => {
    const group = trial(i);
    Object.assign(group[3],{ms:i+0.5, reads:i%2, error:i===0 ? 'timeout' : i===1 ? 'parse' : null});
    return group;
  }).flat();
  const arm = summarize(rows).on_demand;
  assert.equal(arm.tasks,20);
  assert.equal(arm.passed,18);
  assert.equal(arm.errors,2);
  assert.equal(arm.timeouts,1);
  assert.equal(arm.regressed,2);
  assert.equal(arm.model_calls,30);
  assert.equal(arm.tool_calls,10);
  assert.equal(arm.prompt_tokens,400);
  assert.equal(arm.completion_tokens,80);
  assert.equal(arm.total_tokens,480);
  assert.equal(arm.request_bytes,1400);
  assert.equal(arm.response_bytes,240);
  assert.equal(arm.total_bytes,1640);
  assert.equal(arm.total_ms,200);
  assert.equal(arm.p50_ms,9.5);
  assert.equal(arm.p95_ms,18.5);
});

test('an empty answer is correct only on a matching, successful empty task', () => {
  const rows = trial();
  for (const row of rows) row.expected = row.actual = row.supported = [];
  rows[2].error = 'timeout';
  const result = summarize(rows);
  assert.equal(result.off.passed,1);
  assert.equal(result.hints.passed,0);
});

test('reject unpaired rows, duplicate trials, unknown arms and divergent gold sets', () => {
  assert.throws(() => summarize([]));
  for (const index of [0,1,2,3]) {
    const rows = trial();
    assert.throws(() => summarize(rows.toSpliced(index,1)));
    assert.throws(() => summarize([...rows,rows[index]]));
  }
  const rows = trial();
  assert.throws(() => summarize([...rows,{...rows[0],arm:'other'}]));
  rows[2].expected = ['math'];
  assert.throws(() => summarize(rows));
});

test('reject malformed arrays and negative or nonfinite accounting fields', () => {
  for (const invalid of [{ms:NaN},{ms:-1},{reads:-1},{request_bytes:Infinity},
    {prompt_tokens:2.5},{completion_tokens:null},{supported:'math'},{actual:[null]}]) {
    const rows = trial();
    Object.assign(rows[0],invalid);
    assert.throws(() => summarize(rows));
  }
});

test('a denied tool call consumes no follow-up model request', () => {
  const rows = trial();
  Object.assign(rows[3],{reads:1,error:'denied'});
  const {on_demand:arm} = summarize(rows);
  assert.equal(arm.model_calls,1);
  assert.equal(arm.tool_calls,1);
  assert.equal(arm.errors,1);
  assert.equal(arm.passed,0);
});

test('grounded passes require a successful exact answer with evidence for every label', () => {
  const rows = trial();
  rows[0].supported = ['math'];
  rows[1].error = 'invalid';
  rows[2].actual = ['style'];
  const result = summarize(rows);
  assert.equal(result.off.passed,1);
  assert.equal(result.off.grounded_passed,0);
  assert.equal(result.full.grounded_passed,0);
  assert.equal(result.hints.grounded_passed,0);
  assert.equal(result.on_demand.grounded_passed,1);
});

test('count disclosure per empty task regardless of how the model answered', () => {
  const empty = trial(0,'arithmetic');
  for (const row of empty) row.expected = row.actual = row.supported = [];
  empty[1].visible = ['math','style'];
  Object.assign(empty[2],{visible:['math'],error:'timeout'});
  empty[3].visible = [];
  const lesson = trial();
  for (const row of lesson) row.visible = ['math','style'];
  const result = summarize([...empty,...lesson]);
  assert.equal(result.off.empty_task_disclosures,0);
  assert.equal(result.full.empty_task_disclosures,1);
  assert.equal(result.full.grounded_passed,2);
  assert.equal(result.hints.empty_task_disclosures,1);
  assert.equal(result.on_demand.empty_task_disclosures,0);
});

test('published model scores replay against the frozen tasks and matching source evidence',async () => {
  const {readFile} = await import('node:fs/promises');
  const {createHash} = await import('node:crypto');
  const read = name => readFile(new URL(name,import.meta.url),'utf8');
  const frozen = (await read('./holdout.json')).replaceAll('\r\n','\n');
  const digest = createHash('sha256').update(frozen).digest('hex');
  const tasks = new Map(JSON.parse(frozen).map(t => [t.id,t.expected]));
  const facts = {math:'matrix',style:'zh-detail',queue:'retry',react:'reproduce'};
  for (const [mode,file,repeats] of [['labels','model-plan',2],['select','model-select',1]]) {
    const report = JSON.parse(await read('../../docs/'+file+'-windows.json'));
    assert.equal(report.mode,mode);
    assert.equal(report.fixture_sha256,digest);
    assert.equal(report.rows.length,4*repeats*tasks.size);
    assert.deepEqual(summarize(report.rows),report.arms);
    for (const r of report.rows) {
      assert.ok(r.repeat >= 1 && r.repeat <= repeats);
      assert.deepEqual(r.expected,tasks.get(r.id));
      if (r.arm === 'off') assert.deepEqual(r.visible,[]);
      if (r.reads) {
        assert.equal(r.reads,1);
        assert.equal(r.arm,'on_demand');
        assert.ok(r.visible.includes(r.expanded));
      }
      const visible = r.visible.map(key => facts[key]);
      assert.ok(visible.every(Boolean));
      if (r.expanded === 'math' || (r.arm === 'full' && r.visible.includes('math'))) {
        visible.push('2×3','3×4');
      }
      assert.deepEqual(visible.sort(),r.supported.toSorted());
    }
  }
});
