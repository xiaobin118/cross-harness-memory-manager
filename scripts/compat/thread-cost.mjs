// node scripts/compat/thread-cost.mjs PATH_TO_CHM
// Real Codex app-server and CHM. The loopback endpoint scripts when to search
// and expand; this measures request bytes, not the model's discovery rate.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {createCodexSession} from '../../integrations/recall-clients/session.mjs';
import {isolated,modelServer} from './common.mjs';
import {finish} from './codex.mjs';
import {withThread} from './codex-thread.mjs';
import {intentFixture} from './intent-fixture.mjs';

const turns = [
  ['teach','教我 Self-Attention'],
  ['repair','直接修复 React Bug，简短汇报'],
  ['compact',null],
  ['after_compaction','计算 7 × 8。'],
];
const summary = 'thread-cost-summary';
const size = value => Buffer.byteLength(JSON.stringify(value));
const searchItem = i => i.type === 'tool_search_call' || i.type === 'tool_search_output';
let stage = 'setup';

async function measure({project,chm,state,pins},mode,read,{dir,env}) {
  const session = createCodexSession(chm,state);
  const deferred = mode === 'deferred';
  const tool = {control:null,direct:session.tool,deferred:session.deferredTool}[mode];
  const requests = [];
  let name,prompt,context,ticket,output,searched = false;
  function onCall(params) {
    assert.ok(read && name === 'teach' && !output);
    assert.equal(params.callId,'call_chm');
    assert.deepEqual(params.arguments,{ticket});
    const result = session.call(params.arguments);
    assert.ok(result.success);
    output = result.contentItems[0].text;
    const {items} = JSON.parse(output.split('\n').at(-1));
    assert.equal(items.length,1);
    assert.equal(items[0].memory_id,pins.get('math').memory_id);
    assert.equal(items[0].source_id,pins.get('math').source_id);
    assert.equal(items[0].version,1);
    assert.match(items[0].body,/intentfixture-math/);
    return result;
  }

  function respond(req,res,raw) {
    assert.equal(req.method,'POST');
    assert.equal(req.url,'/v1/responses');
    const serial = requests.length;
    const {input,tools,instructions} = JSON.parse(raw);
    assert.doesNotMatch(raw,/intentfixture-(?!math)/);
    for (const value of Object.values(pins.get('private'))) assert.ok(!raw.includes(value));
    if (!output) assert.doesNotMatch(raw,/intentfixture-math/);
    if (prompt) assert.ok(input.some(i => i.role === 'user' && i.content.some(c => c.text === prompt)));
    else assert.equal(tools.length,0);
    if (name === 'after_compaction') assert.ok(JSON.stringify(input).includes(summary));
    const added = tools.filter(t => t.name === 'chm_read');
    assert.equal(added.length,Number(mode === 'direct' && !!prompt));
    const search = tools.find(t => t.type === 'tool_search');
    const discovery = input.filter(searchItem);
    if (name === 'teach' && searched) {
      const found = discovery.find(i => i.type === 'tool_search_output' && i.call_id === 'call_search');
      assert.equal(found.tools.length,1);
      const [ns] = found.tools;
      assert.equal(ns.type,'namespace');
      assert.equal(ns.name,'chm');
      assert.deepEqual(ns.tools.map(t => t.name),['chm_read']);
    }
    if (name === 'teach' && output) {
      const results = input.filter(i => i.type === 'function_call_output' && i.call_id === 'call_chm');
      assert.equal(results.length,1);
      const value = results[0].output;
      assert.equal(typeof value === 'string' ? value : value.map(i => i.text).join(''),output);
    }

    // Compare the same dialogue across independent homes and thread IDs.
    // Exclude native discovery records and the function namespace only for
    // comparison. All byte counts include those fields exactly as received.
    const comparable = JSON.stringify(input.filter(i => !searchItem(i)).map(({id,namespace,...i}) => i))
      .replaceAll(JSON.stringify(dir).slice(1,-1),'[lab]')
      .replaceAll(dir.replaceAll('\\','/'),'[lab]');
    const step = name !== 'teach' ? name : output ? 'expanded' : searched ? 'found' : name;
    requests.push({comparable,instructions,bytes:{
      step,raw:Buffer.byteLength(raw),input:size(input),tools:size(tools),
      chm_read:added.length ? size(added[0]) : 0,tool_search:search ? size(search) : 0,
      search_history:size(input)-size(input.filter(i => !searchItem(i))),
    }});
    const send = item => finish(res,{...item,status:'completed'},'resp_'+serial);
    if (name === 'teach' && read && !output) {
      assert.ok(input.some(i => i.role === 'user' && i.content.some(c => c.text === context)));
      if (deferred && !searched) {
        assert.equal(search.execution,'client');
        searched = true;
        return send({type:'tool_search_call',id:'tsc_0',call_id:'call_search',
          execution:'client',arguments:{query:'chm_read',limit:1}});
      }
      return send({type:'function_call',name:'chm_read',id:'fc_0',call_id:'call_chm',
        ...(deferred ? {namespace:'chm'} : {}),arguments:JSON.stringify({ticket})});
    }
    send({type:'message',role:'assistant',id:'msg_'+serial,
      content:[{type:'output_text',text:prompt ? 'probe-ok' : summary,annotations:[]}]});
  }

  return modelServer(respond,url => withThread({env,project,url,tool,onCall},
    async ({turn,compact,version,threadId}) => {
      for ([name,prompt] of turns) {
        stage = mode+'-'+(read ? 'read-' : 'idle-')+name;
        const count = requests.length;
        const expand = read && name === 'teach';
        if (expand) {
          context = session.prepare(prompt).additionalContext;
          const {items} = JSON.parse(context.split('\n').at(-1));
          ticket = items.find(i => i.memory_id === pins.get('math').memory_id).ticket;
        }
        if (prompt) await turn(prompt,expand ? context : '');
        else await compact();
        session.reset();
        assert.equal(requests.length,count+1+(expand ? (deferred ? 2 : 1) : 0));
      }
      assert.equal(!!output,read);
      assert.equal(searched,deferred && read);
      return {version,threadId,requests};
    }));
}

async function probe(paths) {
  assert.equal(process.argv.length,3);
  const chm = resolve(process.argv[2]);
  const {project} = paths;
  const lab = {project,chm,...await intentFixture(chm,paths)};
  const versions = new Set(), threads = new Set();
  async function compare(read) {
    const modes = read ? ['direct','deferred'] : ['control','direct','deferred'];
    const rows = {}, totals = {};
    let reference;
    for (const mode of modes) {
      const {version,threadId,requests} = await isolated('cost-arm',p => measure(lab,mode,read,p));
      versions.add(version);
      threads.add(threadId);
      stage = 'compare-'+mode;
      const dialogue = requests.filter(r => r.bytes.step !== 'found')
        .map(({comparable,instructions}) => [comparable,instructions]);
      reference ??= dialogue;
      assert.deepEqual(dialogue,reference);
      rows[mode] = requests.map(r => r.bytes);
      totals[mode] = rows[mode].reduce((sum,r) => sum+r.raw,0);
      if (!read) rows[mode].forEach((r,i) => {
        const control = rows.control[i];
        assert.equal(r.input,control.input);
        assert.equal(r.raw-control.raw,r.tools-control.tools);
      });
    }
    return {rows,totals,deferred_minus_direct:totals.deferred-totals.direct};
  }
  const previous = process.cwd();
  try {
    process.chdir(project);
    const idle = await compare(false);
    const scripted_read = await compare(true);
    assert.equal(versions.size,1);
    assert.equal(threads.size,5);
    return {platform:process.platform,node:process.version,codex:[...versions][0],
      provider:'scripted loopback',synthetic:true,model_task_success:null,
      units:'UTF-8 bytes. Raw request body and compact JSON fields. Search history includes separators.',
      equal_dialogue_except:['message IDs','isolated lab prefix','search records','namespace'],
      idle,scripted_read};
  } finally {
    process.chdir(previous);
  }
}

try {
  console.log(JSON.stringify(await isolated('thread-cost',probe),null,2));
} catch {
  console.error(JSON.stringify({passed:false,stage}));
  process.exitCode = 1;
}
