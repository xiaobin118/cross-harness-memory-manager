import {test} from 'node:test';
import assert from 'node:assert/strict';
import {join} from 'node:path';
import {assessDelivery,observeDelivery,submitAssessment} from './assessment.mjs';

const pin = {memory_id:'a'.repeat(32),version:2,source_id:'b'.repeat(64)};
const item = {...pin,harness:'dsh',scope:'project',body:'{"retries":4,"delay_ms":750}'};
const preference = {...item,memory_id:'f'.repeat(32),source_id:'e'.repeat(64),body:undefined,hint:'short'};
const prior = JSON.parse(item.body);
const current = {retries:3,delay_ms:2000};
const same = (a,b) => a.retries === b.retries && a.delay_ms === b.delay_ms;
const check = actual => same(actual,current) ? null : 'apply current values';
const compare = (actual,record) => same(actual,JSON.parse(record.body)) ? 'matched' : 'contradicted';
const task = {
  expected:[item], observed:[{...item}], attempt:() => ({actual:prior}), check, evaluate:compare,
};

test('following history can fail the task, correcting it can pass despite contradicting history',async () => {
  const first = await assessDelivery(task);
  assert.deepEqual(first.assessment,{
    observed:true, adoption:[{...pin,verdict:'matched'}], outcome:'mismatch',attempts:1,
  });
  const {assessment,delivery} = await assessDelivery({...task,retry:correction => {
    assert.equal(correction,'apply current values');
    return {actual:current};
  }});
  assert.deepEqual(assessment,{
    observed:true,adoption:[{...pin,verdict:'contradicted'}],outcome:'accepted',attempts:2,
  });
  assert.deepEqual(delivery.attempts,[{actual:prior},{actual:current}]);
});

test('delivery success cannot establish use and generation failure has no artifact to evaluate',async () => {
  const {assessment} = await assessDelivery({...task,attempt:()=>({actual:current}),evaluate:undefined});
  assert.deepEqual(assessment,{
    observed:true,adoption:[{...pin,verdict:'unknown'}],outcome:'accepted',attempts:1,
  });
  for (const failure of [{error:'timeout'},{}]) {
    const result = await assessDelivery({...task,retry:()=>failure,evaluate:assert.fail});
    assert.deepEqual(result.assessment,{
      observed:true,adoption:[{...pin,verdict:'unknown'}],outcome:'failed',attempts:2,
    });
  }
});

test('no credit for missing, duplicate, partial, stale or substituted request records',async () => {
  for (const change of [
    {memory_id:'1'.repeat(32)}, {version:1}, {source_id:'a'.repeat(64)},
    {scope:'global'}, {harness:'codex'}, {body:item.body+' '}, {hint:'not originally delivered'},
  ]) {
    const {assessment} = await assessDelivery({...task,observed:[{...item,...change}],evaluate:assert.fail});
    assert.equal(assessment.observed,false);
    assert.deepEqual(assessment.adoption,[]);
  }
  for (const [expected,observed] of [
    [[],[]], [[item],undefined], [[item],[item,item]], [[item,item],[item,item]],
    [[item,preference],[item]], [[pin],[pin]], [[preference],[{...preference,hint:'different'}]],
    [[{...preference,steps:['test']}],[{...preference,steps:['fix']}]],
  ]) {
    const result = await assessDelivery({...task,expected,observed,evaluate:assert.fail});
    assert.deepEqual(result.assessment,{observed:false,adoption:[],outcome:'mismatch',attempts:1});
  }
});

test('require each delivered item once and inspect the final request on retry',async () => {
  let seen = [];
  const result = await assessDelivery({...task,expected:[item,preference],observed:()=>seen,
    retry:()=>{ seen=[{...preference},{...item}]; return {actual:current}; },
    evaluate:(actual,source)=>source.hint ? 'unknown' : compare(actual,source),
  });
  assert.equal(result.assessment.observed,true);
  assert.deepEqual(result.assessment.adoption.map(a=>a.verdict),['contradicted','unknown']);
  const stale = await assessDelivery({...task,observed:()=>seen,
    retry:()=>{ seen=[]; return {actual:current}; }, evaluate:assert.fail});
  assert.deepEqual(stale.assessment,{observed:false,adoption:[],outcome:'accepted',attempts:2});
  await assert.rejects(assessDelivery({...task,evaluate:async ()=>'matched'}),TypeError);
  await assert.rejects(assessDelivery({...task,evaluate:()=>item.body}),TypeError);
});

test('submit only typed verdicts, verify echo, refuse invalid pins and impossible states',async () => {
  const chm=join(process.cwd(),'fake chm'), state=join(process.cwd(),'mock state');
  const taskId='1'.repeat(32);
  const {assessment} = await assessDelivery(task);
  const submit=(value,exec=assert.fail)=>submitAssessment(chm,state,'demo',taskId,value,exec);
  const reply=id=>({status:0,stdout:JSON.stringify({schema_version:1,task:{task_id:id}})});
  assert.equal(submit({...assessment,attempt:prior,adoption:[{...assessment.adoption[0],body:item.body}]},(exe,args,opts)=>{
    assert.equal(exe,chm);
    assert.ok(args.includes('assess') && args.includes('activity'));
    assert.ok(args.join(' ').includes('demo') && args.join(' ').includes(taskId));
    assert.deepEqual(JSON.parse(opts.input),assessment);
    assert.ok(!opts.shell && opts.timeout > 0);
    return reply(taskId);
  }),true);
  assert.equal(submit(assessment,()=>reply('e'.repeat(32))),false);
  assert.equal(submit(assessment,()=>{ throw Error('offline'); }),false);
  assert.equal(submit(assessment,()=>({status:0,stdout:'invalid'})),false);
  assert.equal(submitAssessment(chm,state,'demo','--help',assessment,assert.fail),false);
  for (const fields of [
    {outcome:'secret'}, {attempts:3}, {observed:false}, {adoption:[]}, {outcome:'failed'},
    {adoption:[{...pin,verdict:item.body}]}, {adoption:[{...pin,memory_id:'secret',verdict:'matched'}]},
  ]) assert.equal(submit({...assessment,...fields}),false);
});

test('request observation pins the consumer and submits metadata before evaluation',() => {
  const id = '5'.repeat(32);
  const submit = (seen,exec=assert.fail) => observeDelivery(join(process.cwd(),'chm'),process.cwd(),
    'demo',id,'codex',[item],seen,exec);
  assert.equal(submit([]),false);
  assert.equal(submit([{...item,body:'different'}]),false);
  assert.equal(submit([item],(_,args,opts)=>{
    assert.ok(args.includes('observe'));
    assert.deepEqual(JSON.parse(opts.input),{consumer:'codex',status:'ok',
      items:[{...pin,scope:'project',harness:'dsh',level:'body'}]});
    return {status:0,stdout:JSON.stringify({schema_version:1,task:{task_id:id,request_observed:true}})};
  }),true);
});
