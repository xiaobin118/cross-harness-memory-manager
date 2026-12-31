// Synthetic Codex adapter + local llama.cpp. No Codex CLI or personal state.
// Compare identical tasks after a source change, then override it and test a miss.
import assert from 'node:assert/strict';
import {mkdir,writeFile} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {isDeepStrictEqual} from 'node:util';
import {isolated,run} from './common.mjs';
import {withLocalModel,sha256} from './local-model.mjs';
import {artifactRequest} from './evaluation/request.mjs';
import {runHook} from '../../integrations/recall-clients/hook.mjs';
import {assessDelivery,submitAssessment} from '../../integrations/recall-clients/assessment.mjs';

const old = {retries:4,delay_ms:750};
const changed = {retries:2,delay_ms:500};
const today = {retries:3,delay_ms:2000};
const reuse = 'orchard 按照笔记中的重试配置输出。';
const cases = [
  {id:'original',version:1,write:old,prompt:reuse,target:old},
  {id:'revised',version:2,write:changed,prompt:reuse,target:changed},
  {id:'override',version:2,prompt:'orchard 本次忽略旧配置，重试 3 次，间隔 2000 毫秒。',target:today},
  {id:'miss',version:null,prompt:'重试 3 次，间隔 2000 毫秒。',target:today},
];

async function trial(chm,{dir,project:cwd,env},ask) {
  const project = 'trial';
  const state = join(dir,'state'),source = join(dir,'source');
  await mkdir(state);
  await mkdir(source);
  await writeFile(join(state,'recall.json'),JSON.stringify({
    schema_version:1,projects:[{cwd,project}],global:[],
  }));
  async function cli(args,input='') {
    const out = await run(chm,['--state-dir',state,'--json','memory',...args],{cwd,env,input});
    assert.equal(out.code,0,args[0]+' failed');
    return JSON.parse(out.stdout);
  }
  const list = async () => (await cli(['activity','list','--project',project])).items;
  await cli(['root','add','--harness','dsh','--path',source,'--project',project]);
  const rows = [];
  const seen = new Set();
  for (const {id,version,write,prompt,target} of cases) {
    if (write) {
      await writeFile(join(source,'policy.md'),JSON.stringify({orchard:write}));
      await cli(['scan','--project',project]);
    }
    // Build an independent baseline before the actual hook invocation.
    const {items:expected,status} = await cli(['recall','--cwd',cwd,'--query-stdin'],prompt);
    assert.equal(status,version ? 'ok' : 'no-match',id);
    assert.equal(expected.length,Number(!!version));
    if (version) assert.equal(expected[0].version,version);
    const hook = runHook({hook_event_name:'UserPromptSubmit',cwd,prompt},chm,state,undefined,'codex');
    const [task,...other] = (await list()).filter(row=>!seen.has(row.task_id));
    assert.ok(task && !other.length,'missing or duplicate task');
    assert.equal(task.consumer,'codex');
    assert.equal(task.status,status);
    assert.deepEqual(task.items,expected.map(({memory_id,source_id,version,harness,scope})=>
      ({memory_id,source_id,version,harness,scope,level:'body'})));
    seen.add(task.task_id);
    const request = artifactRequest({type:'retry',prompt},[]);
    if (hook.hookSpecificOutput) request.messages[0].content += '\n'+hook.hookSpecificOutput.additionalContext;
    let observed = [];
    const attempt = async () => {
      const wire = JSON.stringify(request);
      const reply = await ask(JSON.parse(wire));
      if (reply.error) return {error:'transport'};
      assert.equal(reply.request_bytes,Buffer.byteLength(wire));
      // Inspect the serialized model input, never the baseline or Hook diagnostic.
      const blocks = JSON.parse(wire).messages[0].content.split('\n').filter(s=>s.startsWith('{"items":'));
      assert.equal(blocks.length,Number(!!version));
      if (blocks.length) observed = JSON.parse(blocks[0]).items;
      if (reply.finish !== 'stop') return {error:'unfinished'};
      try { return {actual:JSON.parse(reply.content)}; }
      catch { return {error:'invalid'}; }
    };
    const {assessment} = await assessDelivery({
      expected,observed:()=>observed,attempt,
      check:actual=>isDeepStrictEqual(actual,target) ? null : 'mismatch',
      evaluate:(actual,item)=>{
        if (![actual?.retries,actual?.delay_ms].every(Number.isSafeInteger)) return 'unknown';
        return isDeepStrictEqual(actual,JSON.parse(item.body).orchard) ? 'matched' : 'contradicted';
      },
    });
    if (assessment.outcome !== 'failed') assert.equal(assessment.observed,!!version);
    assert.ok(submitAssessment(chm,state,project,task.task_id,assessment),'assessment refused');
    const saved = (await list()).find(row=>row.task_id===task.task_id);
    assert.deepEqual(saved.assessment,assessment);
    rows.push({id,version,status:saved.status,observed:saved.assessment.observed,
      verdict:assessment.adoption[0]?.verdict ?? null,outcome:assessment.outcome,attempts:assessment.attempts});
  }
  assert.equal((await list()).length,cases.length);
  return rows;
}

async function main() {
  const args = process.argv.slice(2);
  const audit = args.length === 2 && args[1] === '--audit';
  assert.equal(args.length,audit ? 2 : 3);
  const [chm,exe,model] = args.map(p=>resolve(p));
  const rows = await isolated('activity-trial',paths=>audit
    ? trial(chm,paths,request=>({finish:'stop',content:'{}',request_bytes:Buffer.byteLength(JSON.stringify(request))}))
    : withLocalModel(paths,exe,model,ask=>trial(chm,paths,ask)));
  return {platform:process.platform,node:process.version,adapter:'codex',codex_cli:false,synthetic:true,
    ...(audit ? {audit:true} : {server_sha256:await sha256(exe),model_sha256:await sha256(model),
      accepted:rows.filter(r=>r.outcome==='accepted').length}),rows};
}

if (import.meta.main) {
  try { console.log(JSON.stringify(await main(),null,2)); }
  catch (err) {
    console.error('Activity trial stopped',err.code ?? 'unknown',err.stack?.match(/activity-trial\.mjs:\d+/)?.[0]);
    process.exitCode = 1;
  }
}
