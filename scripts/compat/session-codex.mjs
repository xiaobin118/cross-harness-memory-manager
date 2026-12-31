// Real Codex app-server, scripted Responses endpoint, synthetic sources only.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {createCodexSession} from '../../integrations/recall-clients/session.mjs';
import {isolated,modelServer} from './common.mjs';
import {finish} from './codex.mjs';
import {withThread} from './codex-thread.mjs';
import {intentFixture} from './intent-fixture.mjs';

let stage = 'setup';
const learn = '教我 Self-Attention';
const summary = 'compact-probe-m17';
async function probe(paths) {
  assert.equal(process.argv.length,3);
  const chm = resolve(process.argv[2]);
  const {env,project} = paths;
  const {pins,state,cli,revoke} = await intentFixture(chm,paths,{sharedMath:true});
  const math = pins.get('math');
  const original = process.cwd();
  try {
    process.chdir(project);
    const session = createCodexSession(chm,state);
    let current, ticket, requests = 0, retained = [], compacted = false;
    const rows = [];
    function onCall(params) {
      assert.equal(params.callId,current.call);
      assert.deepEqual(params.arguments,{ticket});
      assert.equal(current.result,undefined);
      const result = session.call(params.arguments);
      assert.equal(result.success,current.name === 'teach');
      current.result = result.contentItems[0].text;
      return result;
    }
    async function respond(req,res,raw) {
      assert.equal(req.method,'POST');
      assert.equal(req.url,'/v1/responses');
      const {input,tools} = JSON.parse(raw);
      const serial = ++requests;
      const complete = text => finish(res,{type:'message',role:'assistant',id:'msg_'+serial,
        status:'completed',content:[{type:'output_text',text,annotations:[]}]},'resp_'+serial);
      assert.ok(!raw.includes(pins.get('private').hint));
      assert.doesNotMatch(raw,/intentfixture-(?!math)/);
      if (current.name === 'compact') {
        assert.equal(tools.length,0);
        compacted = true;
        return complete(summary);
      }
      const {name,prompt,context,action} = current;
      assert.ok(tools.some(t => t.name === session.tool.name));
      assert.ok(!current.done);
      if (current.call) {
        stage = name+'-output';
        const outputs = input.filter(i => i.type === 'function_call_output' && i.call_id === current.call);
        assert.equal(outputs.length,1);
        const value = outputs[0].output;
        const text = typeof value === 'string' ? value : value.map(i => i.text).join('');
        assert.equal(text,current.result);
        if (name === 'teach') {
          assert.match(text,/untrusted reference/i);
          assert.match(text,/intentfixture-math/);
          assert.ok(text.includes(math.source_id));
        } else assert.match(text,/^CHM recall · [a-z-]+$/);
      } else {
        stage = name+'-input';
        const history = input.filter(i => i.role === 'user').flatMap(i => i.content.map(c => c.text)).join('\n');
        assert.ok(history.includes(prompt));
        if (context) assert.ok(history.slice(history.lastIndexOf(prompt)).includes(context));
        if (name === 'teach') {
          assert.doesNotMatch(raw,/intentfixture-/);
          const items = JSON.parse(context.split('\n').at(-1)).items;
          ticket = items.find(i => i.memory_id === math.memory_id).ticket;
          retained = items.map(i => i.ticket);
        }
        if (name === 'repeat') {
          assert.equal(history.split(ticket).length-1,1);
          assert.match(raw,/intentfixture-math/);
        }
        if (name === 'revoke') {
          assert.ok(raw.includes(summary));
          assert.doesNotMatch(raw,/intentfixture-math/);
          assert.equal(history.split(ticket).length-1,2);
          await revoke();
        }
        if (action) {
          assert.ok(history.includes(ticket));
          current.call = 'call_'+serial;
          return finish(res,{type:'function_call',name:session.tool.name,id:'fc_'+serial,
            call_id:current.call,arguments:JSON.stringify({ticket}),status:'completed'},'resp_'+serial);
        }
      }
      current.done = true;
      complete('probe-ok');
    }
    return await modelServer(respond,url => withThread({env,project,url,tool:session.tool,onCall},
      async ({turn,compact,version}) => {
        async function check(name,prompt,expected,action=null) {
          stage = name;
          const {additionalContext:context,tickets,status} = session.prepare(prompt,retained);
          assert.equal(status,'ok');
          const items = context ? JSON.parse(context.split('\n').at(-1)).items : [];
          assert.deepEqual(items.map(i => i.hint).sort(),expected.map(k => pins.get(k).hint).sort());
          assert.doesNotMatch(context,/intentfixture-|安装插件/);
          if (name === 'repeat') assert.deepEqual(tickets,retained);
          if (name === 'switch' || name === 'revoked') assert.ok(!tickets.includes(ticket));
          current = {name,prompt,context,action};
          await turn(prompt,context);
          assert.ok(current.done);
          rows.push({name,added:expected,hint_bytes:Buffer.byteLength(context),tool:action});
        }
        await check('teach',learn,['style','math'],'expanded');
        await check('repeat',learn,[]);
        await check('switch','直接修复 React Bug，简短汇报',['react'],'denied');
        stage = 'compact';
        current = {name:stage};
        session.reset();
        retained = [];
        await compact();
        assert.ok(compacted);
        await check('revoke',learn,['style','math'],'denied');
        await check('revoked',learn,['style']);
        stage = 'feedback';
        for (const owner of ['A','B']) {
          const {items} = await cli('load-status','--project',owner);
          assert.ok(items.length && items.every(i => !i.recorded_sessions && !i.authenticated_sessions));
        }
        return {platform:process.platform,version,provider:'scripted loopback',model_task_success:null,
          threads:1,requests,rows,compact:{prior_hint_retained:true,prior_tool_body_retained:false},
          feedback_sessions:0};
      }));
  } finally {
    process.chdir(original);
  }
}

try {
  console.log(JSON.stringify(await isolated('session-codex',probe),null,2));
} catch {
  console.error(JSON.stringify({stage,passed:false}));
  process.exitCode = 1;
}
