// node scripts/compat/revocation.mjs PATH_TO_CHM
// Real CLI, synthetic host events. Inspect new outputs only, not existing history.
import assert from 'node:assert/strict';
import {mkdir,readFile,writeFile} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {createCodexReader,runHook,runLayeredHook} from '../../integrations/recall-clients/hook.mjs';
import {createCodexSession} from '../../integrations/recall-clients/session.mjs';
import {apply} from '../../integrations/recall-dsh/index.mjs';
import {isolated,run} from './common.mjs';
import {intentFixture} from './intent-fixture.mjs';

let stage = 'setup';
const learn = '教我 Self-Attention';
const query = 'intentfixture';
const unpack = text => JSON.parse(text.split('\n').at(-1)).items;

try {
  assert.equal(process.argv.length,3);
  const chm = resolve(process.argv[2]);
  await isolated('revocation', async lab => {
    const {dir,env,project} = lab;
    const {state,pins,cli} = await intentFixture(chm,lab);
    const owner = join(dir,'owner');
    await mkdir(owner);
    const local = pins.get('math');
    const shared = pins.get('private');
    const config = join(state,'recall.json');
    const routes = JSON.parse(await readFile(config,'utf8'));
    routes.projects.push({cwd:owner,project:'B'});
    const grant = {project:'B',memory_id:shared.memory_id,version:1};
    const save = global => writeFile(config,JSON.stringify({...routes,global}));
    const body = await readFile(join(dir,'B','math.md'),'utf8');
    const event = prompt => ({hook_event_name:'UserPromptSubmit',cwd:project,prompt});
    const recall = (...args) => cli('recall','--cwd',project,...args);
    const full = () => recall('--query',query);
    const layered = () => recall('--layered-codex','--query',learn);
    const byId = (items,pin) => items.find(item => item.memory_id === pin.memory_id);
    const forbidden = [shared.memory_id,shared.source_id,shared.hint,'intentfixture-private'];
    function hidden(reply) {
      const wire = JSON.stringify(reply);
      for (const marker of forbidden) assert.ok(!wire.includes(marker));
    }

    // Use the plugin's actual pre-step handler with a synthetic host decision.
    let preStep;
    apply({on(name,fn) {
      assert.equal(name,'agent/pre-step');
      preStep = fn;
    }},{chm,state,enabled:true});
    async function fullPaths(visible) {
      const direct = await full();
      const hook = runHook(event(query),chm,state);
      const dsh = await preStep({agent:{session:{header:{cwd:project}}},step:1,
        signal:new AbortController().signal}, async () => ({kind:'enter',
        messages:[{role:'user',content:[{type:'text',text:query}]}]}));
      assert.equal(dsh.messages.length,2);
      const plugin = JSON.parse(dsh.messages[1].content[0].text.split('\n').at(-1));
      for (const items of [direct.items,unpack(hook.hookSpecificOutput.additionalContext),plugin]) {
        // A/math.md and B/math.md share a name, not an identity or grant.
        assert.equal(byId(items,local).scope,'project');
        if (visible) {
          const match = byId(items,shared);
          assert.equal(match.scope,'global');
          assert.equal(match.body,body);
        } else {
          assert.equal(byId(items,shared),undefined);
        }
      }
      if (!visible) hidden({direct,hook,dsh});
    }

    const previous = process.cwd();
    try {
      process.chdir(project);
      const read = createCodexReader(chm,state);
      const session = createCodexSession(chm,state);
      stage = 'shared';
      await save([grant]);
      const audit = await cli('audit');
      await fullPaths(true);
      const candidate = byId((await layered()).items,shared);
      const {ticket} = candidate;
      forbidden.push(ticket);
      assert.equal(candidate.scope,'global');
      assert.equal(candidate.hint,shared.hint);
      assert.equal(candidate.body,undefined);
      const hook = runLayeredHook(event(learn),chm,state);
      assert.equal(byId(unpack(hook.hookSpecificOutput.additionalContext),shared).ticket,ticket);
      const initial = session.prepare(learn);
      assert.ok(initial.tickets.includes(ticket));
      const expand = () => recall('--expand-codex',ticket);
      assert.equal((await expand()).items[0].body,body);
      assert.equal(unpack(read(ticket))[0].body,body);
      const result = session.call({ticket});
      assert.equal(result.success,true);
      assert.equal(unpack(result.contentItems[0].text)[0].body,body);

      async function denied(client) {
        // Try the already issued ticket before the next prepare clears it.
        const failed = client.call({ticket});
        assert.equal(failed.success,false);
        const old = await expand();
        assert.deepEqual(old.items,[]);
        const direct = await layered();
        assert.equal(byId(direct.items,local).scope,'project');
        const hook = runLayeredHook(event(learn),chm,state);
        assert.ok(hook.hookSpecificOutput.additionalContext);
        const kept = client.prepare(learn,initial.tickets);
        assert.equal(kept.status,'ok');
        assert.equal(kept.additionalContext,'');
        assert.deepEqual(kept.tickets,initial.tickets.filter(t => t !== ticket));
        const fresh = client.prepare(learn);
        assert.ok(fresh.additionalContext);
        const retried = client.call({ticket});
        assert.equal(retried.success,false);
        hidden({failed,old,direct,hook,kept,fresh,retried,reader:read(ticket)});
      }

      stage = 'revoke-share';
      await save([]);
      await denied(session);
      await fullPaths(false);
      stage = 'owner-still-readable';
      const own = await cli('recall','--cwd',owner,'--layered-codex','--query',learn);
      const current = byId(own.items,shared);
      assert.equal(current.scope,'project');
      assert.equal((await cli('recall','--cwd',owner,'--expand-codex',current.ticket)).items[0].body,body);
      assert.deepEqual((await recall('--expand-codex',current.ticket)).items,[]);
      assert.deepEqual(await cli('audit'),audit);

      stage = 'rescan-and-restart';
      assert.deepEqual((await cli('scan')).gaps,[]);
      await denied(createCodexSession(chm,state));
      await fullPaths(false);

      // Deleting a card stops layered delivery while leaving the full grant intact.
      stage = 'remove-card-only';
      await save([grant]);
      assert.ok(session.prepare(learn).tickets.includes(ticket));
      const input = JSON.stringify({action:'remove',memory_id:shared.memory_id,version:1});
      async function remove(...args) {
        const result = await run(chm,['--state-dir',state,'--json','memory','agent','cards',
          '--project','B','--edit-stdin',...args],{env,cwd:dir,input});
        assert.equal(result.code,0);
        return JSON.parse(result.stdout).cards;
      }
      const preview = await remove();
      assert.equal(preview.global,true);
      assert.equal(preview.applied,false);
      assert.equal((await remove('--apply',preview.token)).applied,true);
      await denied(session);
      await fullPaths(true);
    } finally {
      process.chdir(previous);
    }
  });
  console.log(JSON.stringify({platform:process.platform,passed:true,share_revoked:true,
    owner_preserved:true,rescan_and_restart:true,card_only_removal_preserved_full_grant:true}));
} catch {
  console.error(JSON.stringify({stage,passed:false}));
  process.exitCode = 1;
}
