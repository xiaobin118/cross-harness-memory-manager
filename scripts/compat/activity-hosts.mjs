// Opt-in, isolated actual CLI requests to loopback. No model or task verdict.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {isolated, run} from './common.mjs';
import {probeClients} from './recall-clients.mjs';
import {probeDsh} from './recall-dsh.mjs';

const chm = resolve(process.argv[2]);
const profile = process.argv[3] === '--profile';
await isolated('activity-hosts',async ({dir,project:cwd,env}) => {
  const state = join(dir,'state'), source = join(dir,'source'), query = profile ? 'check #orchard' : 'orchard';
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
  const forbidden = 'private-claude-body';
  if (profile) {
    const owner = join(dir,'claude');
    await mkdir(owner);
    await writeFile(join(owner,'workflow.md'),'---\ntype: feedback\n---\n'+forbidden);
    await cli(['root','add','--project','owner','--harness','claude','--path',owner,'--claude-native']);
    await cli(['scan']);
    const [entry] = (await cli(['catalog','--project','owner'])).items;
    assert.equal(entry.native_type,'feedback');
    const {memory_id,version} = entry;
    const edit = async proposal => {
      const args = ['agent','profile','--project','owner','--edit-stdin'];
      const data = JSON.stringify({memory_id,version,...proposal});
      const preview = await cli(args,data);
      await cli([...args,'--apply',preview.cards.token],data);
    };
    await edit({action:'set',kind:'experience',evidence:'practice',topics:['#orchard'],hint:'Check release cache.'});
    await edit({action:'share',target:'demo'});
    assert.equal((await cli(['recall','--cwd',cwd,'--query',forbidden])).items.length,0);
  }
  const [expected] = (await cli(['recall','--cwd',cwd,'--query',query,...(profile ? ['--profile'] : [])])).items;
  if (profile) {
    assert.equal(expected.hint,'Check release cache.');
    assert.equal(expected.harness,'claude');
    assert.ok(!('body' in expected || 'ticket' in expected));
  }
  const options = {chm,state,cwd,query,expected,activity:true,forbidden:profile ? forbidden : undefined};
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
    assert.ok(result.first_request_verified && (profile ? result.hint_verified : result.body_verified));
    const {memory_id,source_id,memory_version:version,harness,scope} = result;
    const observation = {consumer,status:'ok',items:[{memory_id,source_id,version,harness,scope,level:profile ? 'hint' : 'body'}]};
    const {task} = await cli(['activity','observe',...project,'--task',task_id],JSON.stringify(observation));
    assert.equal(task.request_observed,true);
    assert.equal(task.assessment,null);
    console.log(consumer,result.version,'received',harness,'v'+version);
  }
  assert.ok((await list()).every(t => t.request_observed));
});
