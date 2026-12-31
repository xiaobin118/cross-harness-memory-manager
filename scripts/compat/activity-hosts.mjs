// Opt-in, isolated actual CLI requests to loopback. No model or task verdict.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {isolated, run} from './common.mjs';
import {probeClients} from './recall-clients.mjs';
import {probeDsh} from './recall-dsh.mjs';

const chm = resolve(process.argv[2]);
await isolated('activity-hosts',async ({dir,project:cwd,env}) => {
  const state = join(dir,'state'), source = join(dir,'source'), query = 'orchard';
  for (const path of [source,state,join(cwd,'.git')]) await mkdir(path);
  await writeFile(join(source,'topic.md'),'orchard synthetic observation');
  await writeFile(join(state,'recall.json'),JSON.stringify({schema_version:1,projects:[{cwd,project:'demo'}],global:[]}));
  async function cli(args,input = '') {
    const out = await run(chm,['--state-dir',state,'--json','memory',...args],{env,cwd,input});
    assert.equal(out.code,0,out.stderr);
    return JSON.parse(out.stdout);
  }
  const project = ['--project','demo'];
  const list = async () => (await cli(['activity','list',...project])).items;
  await cli(['root','add',...project,'--harness','dsh','--path',source]);
  await cli(['scan']);
  const [expected] = (await cli(['recall','--cwd',cwd,'--query',query])).items;
  const options = {chm,state,cwd,query,expected,activity:true};
  const hosts = {dsh:await probeDsh(options),...await probeClients(options)};
  const tasks = await list();
  assert.equal(tasks.length,3);
  // One process per consumer in a new state. Production integrations must
  // bind the exact task ID at dispatch, never guess from a latest timestamp.
  for (const [consumer,result] of Object.entries(hosts)) {
    const matches = tasks.filter(t => t.consumer === consumer);
    assert.equal(matches.length,1);
    const [{task_id,request_observed}] = matches;
    assert.equal(request_observed,false);
    assert.ok(result.first_request_verified && result.body_verified);
    const {memory_id,source_id,memory_version:version,harness,scope} = result;
    const observation = {consumer,status:'ok',items:[{memory_id,source_id,version,harness,scope,level:'body'}]};
    const {task} = await cli(['activity','observe',...project,'--task',task_id],JSON.stringify(observation));
    assert.equal(task.request_observed,true);
    assert.equal(task.assessment,null);
    console.log(consumer,result.version,'received',harness,'v'+version);
  }
  assert.ok((await list()).every(t => t.request_observed));
});
