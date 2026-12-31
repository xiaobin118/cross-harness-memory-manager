// Opt-in real CLI acceptance. Only this synthetic workspace is ever configured.
// Host probes verify the structured CHM block in the actual model request.
import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
import {mkdir, readFile, realpath, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {isolated, run} from './common.mjs';
import {probeClients} from './recall-clients.mjs';
import {probeDsh, writeDsh} from './recall-dsh.mjs';

const chm = await realpath(process.argv[2]);
const result = await isolated('recall-loop', async ({dir,project:cwd,env}) => {
  const state = join(dir,'state');
  const other = join(dir,'other');
  const source = join(cwd,'.dsh','memory');
  const project = ['--project','demo'];
  const query = 'orchard';
  for (const path of [join(cwd,'.git'),source,state,join(other,'.git')]) await mkdir(path,{recursive:true});
  const projects = [{cwd,project:'demo'},{cwd:other,project:'other'}];
  const route = global => writeFile(join(state,'recall.json'),
    JSON.stringify({schema_version:1,projects,global}), {mode:0o600});
  await route([]);
  async function memory(args, input='') {
    const out = await run(chm,['--state-dir',state,'--json','memory',...args],{env,cwd,input});
    assert.equal(out.code,0,'CHM '+args[0]+' failed');
    const payload = JSON.parse(out.stdout);
    assert.equal(payload.schema_version,1);
    return payload;
  }
  const recall = path => memory(['recall','--cwd',path,'--query-stdin'],query);
  const status = async id => (await memory(['load-status',...project])).items.find(i=>i.memory_id===id);
  await memory(['root','add',...project,'--harness','dsh','--path',source]);
  let previous;
  const rounds = [];
  const controls = {};
  let globalHosts;
  for (const version of [1,2]) {
    const body = 'orchard decision '+randomUUID()+'\n';
    const writer = await writeDsh({chm,state,cwd,body});
    const scan = await memory(['scan',...project]);
    const view = await recall(cwd);
    assert.equal(view.status,'ok');
    assert.equal(view.items.length,1);
    const item = view.items[0];
    assert.equal(item.version,version);
    assert.equal(item.body,body);
    assert.equal(item.scope,'project');
    assert(scan.items.some(row=>row.memory_id===item.memory_id && row.version===version));
    if (previous) {
      assert.equal(item.memory_id,previous.memory_id);
      assert.equal(item.source_id,previous.source_id);
      assert.notEqual(item.body,previous.body);
      const stale = await recall(other);
      assert.equal(stale.status,'stale-version');
      assert.equal(stale.items.length,0);
      await route([]);
    }
    assert.equal((await recall(other)).items.length,0);
    const endpoint = await status(item.memory_id);
    assert.equal(endpoint.session_loaded,'unknown');
    assert.equal(endpoint.tool_read,'unknown');
    assert.equal(endpoint.file_published,'unknown');
    const options = {chm,state,cwd,query,expected:item};
    const hosts = {dsh:await probeDsh(options), ...await probeClients(options)};
    for (const [name,host] of Object.entries(hosts)) {
      assert.equal(host.memory_id,item.memory_id);
      assert.equal(host.source_id,item.source_id);
      assert.equal(host.memory_version,version);
      assert.equal(host.session_loaded,true);
      assert.equal(host.body_verified,true);
      assert(host.first_request_verified);
      // One local observation per independently verified process. Never
      // derive load evidence from recall output alone or from an index.
      const report = JSON.stringify({schema_version:1, producer:'external',
        session_id:name+'-'+randomUUID(), observations:[{
          memory_id:item.memory_id,source_id:item.source_id,version,
          binding_position:endpoint.binding_position,kind:'session-loaded',
        }]});
      await memory(['evidence','record',...project],report);
    }
    const {file_published,session_loaded,tool_read,recorded_sessions} = await status(item.memory_id);
    assert.equal(recorded_sessions,3);
    assert.equal(session_loaded,'reported');
    assert.equal(tool_read,'unknown');
    assert.equal(file_published,'unknown');
    assert.equal(await readFile(join(source,'orchard.md'),'utf8'),body);
    const repeat = await memory(['scan',...project]);
    assert(repeat.items.some(row=>row.memory_id===item.memory_id && row.version===version && row.action==='unchanged'));
    rounds.push({version,writer,hosts,load_status:{file_published,session_loaded,tool_read,recorded_sessions},
      repeat_scan:'unchanged'});
    if (version===1) {
      await route([{project:'demo',memory_id:item.memory_id,version}]);
      const shared = await recall(other);
      assert.equal(shared.items[0].scope,'global');
      assert.equal(shared.items[0].body,body);
      const args = {...options,cwd:other,expected:shared.items[0]};
      globalHosts = {dsh:await probeDsh(args),...await probeClients(args)};
      for (const host of Object.values(globalHosts)) {
        assert.equal(host.scope,'global');
        assert.equal(host.memory_version,version);
        assert.equal(host.memory_id,item.memory_id);
        assert.equal(host.source_id,item.source_id);
        assert(host.first_request_verified && host.body_verified && host.session_loaded);
      }
    } else {
      for (const mode of ['disabled','unavailable']) {
        const args = {...options,mode};
        controls[mode] = {dsh:await probeDsh(args),...await probeClients(args)};
      }
    }
    previous=item;
  }
  return {schema_version:1,platform:process.platform,arch:process.arch,node:process.version,
    synthetic:true,provider:'loopback mock',observation:'external',rounds,controls,
    cross_project:'isolated',global_v1:'approved',global_hosts:globalHosts,global_v2:'stale-version'};
});
console.log(JSON.stringify(result,null,2));
