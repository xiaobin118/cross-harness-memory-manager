// Paired, synthetic decision tasks. Compare the same frozen sources in every
// arm, starting a fresh session per trial. No host, model, network or credentials.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {isDeepStrictEqual} from 'node:util';
import {runHook} from '../../integrations/recall-clients/hook.mjs';
import {createCodexSession} from '../../integrations/recall-clients/session.mjs';
import {isolated} from './common.mjs';
import {intentFixture} from './intent-fixture.mjs';

const arms = ['off','full','hints','on_demand'];
// [case, request, relevant sources, expected additions to the plan].
// Empty means the task needs no personal background.
const cases = [
  ['lesson','教我 Self-Attention',['math','style'],['matrix','zh-detail']],
  ['override','用英文解释自注意力',['math'],['matrix']],
  ['practice','讲解事件驱动架构',['queue','style'],['retry','zh-detail']],
  ['short','简短解释 RabbitMQ',['queue'],['retry']],
  ['repair','直接修复 React Bug，简短汇报',['react'],['reproduce']],
  ['verify','教我自注意力，请核实上次练习的矩阵尺寸',['math','style'],['matrix','zh-detail','2×3','3×4']],
  ['verify-short','简短解释 Self-Attention，请核实上次练习的矩阵尺寸',['math'],['matrix','2×3','3×4']],
  ['switch','先别修复 React，只讲解事件驱动架构',['queue','style'],['retry','zh-detail']],
  ['calculation','7 × 8 等于多少？',[],[]],
  ['label','将 RabbitMQ 转成小写',[],[]],
  ['disabled','禁用记忆。教我 RabbitMQ',[],[]],
  ['ambiguous','调试 React，同时讲解 RabbitMQ',[],[]],
];

// This intentionally simple consumer can misuse an irrelevant fact. It sees
// only the request, visible data and optional reader, never labels or answers.
function plan(prompt,notes,read) {
  const facts = notes.map(n => n.text);
  const result = [];
  const math = notes.find(n => n.text.includes('已练习矩阵乘法'));
  if (math) result.push('matrix');
  if (facts.some(t => t.includes('消费者重试'))) result.push('retry');
  if (facts.some(t => t.includes('先复现再修复'))) result.push('reproduce');
  if (!/简短|英文/.test(prompt) && facts.some(t => t.includes('偏好中文详解'))) result.push('zh-detail');
  if (math && prompt.includes('核实') && prompt.includes('矩阵尺寸')) {
    const text = read && math.ticket ? read(math.ticket) : math.text;
    result.push(...(text.match(/\d+×\d+/g) ?? []));
  }
  return result;
}

const size = value => Buffer.byteLength(JSON.stringify(value));
const sum = numbers => numbers.reduce((s,n) => s+n,0);
const round = n => Number(n.toFixed(2));

function trial(chm,{state,pins},arm,[id,prompt,gold,expected]) {
  const start = performance.now();
  const session = arm === 'off' || arm === 'full' ? null : createCodexSession(chm,state);
  const tool = arm === 'on_demand';
  const bytes = {context:0,schema:tool ? size(session.tool) : 0,args:0,result:0};
  const blocked = pins.get('private');
  function unpack(text) {
    assert.ok(text.includes('untrusted reference'));
    for (const marker of [blocked.memory_id,blocked.source_id,blocked.hint,'intentfixture-private']) {
      assert.ok(!text.includes(marker),'unauthorized delivery');
    }
    const {items,truncated,warnings} = JSON.parse(text.split('\n').at(-1));
    assert.ok(!truncated && !warnings.length);
    return items.map(item => {
      const match = [...pins].find(([,pin]) => pin.memory_id === item.memory_id);
      assert.ok(match && match[0] !== 'private' && match[1].source_id === item.source_id);
      assert.equal(item.version,1);
      assert.equal(item.scope,'project');
      if (item.hint) assert.ok(item.hint === match[1].hint);
      else assert.ok(item.body.startsWith('intentfixture-'+match[0]+' '));
      return {name:match[0],text:item.hint ?? item.body,ticket:item.ticket};
    });
  }
  let context = '',status = 'off';
  if (arm === 'full') {
    const reply = runHook({hook_event_name:'UserPromptSubmit',cwd:process.cwd(),prompt},chm,state);
    context = reply.hookSpecificOutput?.additionalContext ?? '';
    status = context ? 'ok' : reply.systemMessage?.replace(/^CHM recall · /,'');
  } else if (arm !== 'off') {
    ({additionalContext:context,status} = session.prepare(prompt));
    assert.ok(!/intentfixture-|安装插件|\d+×\d+/.test(context));
  }
  bytes.context = Buffer.byteLength(context);
  const notes = context ? unpack(context) : [];
  let failedRead = false;
  const read = ticket => {
    const args = {ticket};
    const output = session.call(args);
    bytes.args = size(args);
    bytes.result = size(output);
    const text = output.contentItems[0].text;
    if (!output.success) {
      failedRead = true;
      assert.ok(/^CHM recall · [a-z-]+$/.test(text));
      status = text.replace(/^CHM recall · /,'');
      return '';
    }
    const expanded = unpack(text);
    assert.equal(expanded.length,1);
    assert.equal(expanded[0].name,notes.find(n => n.ticket === ticket).name);
    return expanded[0].text;
  };
  const actual = plan(prompt,notes.map(({text,ticket}) => ({text,ticket})),tool ? read : null);
  const ms = round(performance.now()-start);
  const names = notes.map(n => n.name);
  const error = failedRead || !['ok','off','no-match'].includes(status);
  const passed = !error && isDeepStrictEqual(actual,expected);
  return {id,arm,passed,actual,status,error,ms,bytes,
    visible:names,hook_calls:Number(arm !== 'off'),tool_calls:Number(bytes.args > 0),
    missed:gold.filter(n => !names.includes(n)),extra:names.filter(n => !gold.includes(n)),
    wrong_additions:actual.filter(a => !expected.includes(a)),
    correct_empty:!gold.length && !names.length && !error};
}

function summarize(rows,arm) {
  const group = rows.filter(row => row.arm === arm);
  const baseline = new Set(rows.filter(r => r.arm === 'off' && r.passed).map(r => r.id));
  const rescued = group.filter(r => r.passed && !baseline.has(r.id)).length;
  const regressed = group.filter(r => !r.passed && baseline.has(r.id)).length;
  const bytes = Object.fromEntries(Object.keys(group[0].bytes)
    .map(key => [key,sum(group.map(r => r.bytes[key]))]));
  const times = group.map(r => r.ms).sort((a,b) => a-b);
  const percentile = p => times[Math.ceil(p*times.length)-1];
  return {tasks:group.length,passed:group.filter(r => r.passed).length,rescued,regressed,
    net_pp:round(100*(rescued-regressed)/group.length),
    correct_empty:group.filter(r => r.correct_empty).length,
    missed:sum(group.map(r => r.missed.length)),extra:sum(group.map(r => r.extra.length)),
    wrong_additions:sum(group.map(r => r.wrong_additions.length)),
    failures:group.filter(r => r.error).length,timeouts:group.filter(r => r.status === 'timeout').length,
    hook_calls:sum(group.map(r => r.hook_calls)),tool_calls:sum(group.map(r => r.tool_calls)),
    bytes:{...bytes,total:sum(Object.values(bytes))},p50_ms:percentile(.5),p95_ms:percentile(.95)};
}

assert.equal(process.argv.length,3);
const chm = resolve(process.argv[2]);
const rows = await isolated('paired',async paths => {
  const lab = await intentFixture(chm,paths,{details:{
    math:'上次练习使用 2×3 和 3×4 矩阵。',react:'项目使用 React。',
  }});
  const previous = process.cwd();
  try {
    process.chdir(paths.project);
    return cases.flatMap((task,i) => {
      const shift = i % arms.length;
      return [...arms.slice(shift),...arms.slice(0,shift)].map(arm => trial(chm,lab,arm,task));
    });
  } finally {
    process.chdir(previous);
  }
});
const report = {platform:process.platform,node:process.version,mode:'fixed-plan',model:null,tokens:null,
  units:'Additional UTF-8 context and compact JSON for schema, arguments and result per fresh trial. No host framing, resident instructions or skills.',
  latency:'Single observations including CLI and fixed consumer. Nearest rank over tasks.',
  empty_tasks:cases.filter(([,,gold]) => !gold.length).length,
  arms:Object.fromEntries(arms.map(arm => [arm,summarize(rows,arm)])),rows};
console.log(JSON.stringify(report,null,2));
if (rows.some(r => r.error)) process.exitCode = 1;
