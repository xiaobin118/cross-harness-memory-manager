// node scripts/compat/session-guards.mjs PATH_TO_CHM
// Exercise the trusted session adapter against a real local CLI. Emit counts only.
import assert from 'node:assert/strict';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {isolated} from './common.mjs';
import {intentFixture} from './intent-fixture.mjs';

let stage = 'setup';
const learn = '教我 Self-Attention';
const fix = '直接修复 React Bug，简短汇报';
const counts = {turns:0, expanded:0, denied:0, suppressed:0};
function unpack(text) {
  assert.match(text, /untrusted reference/i);
  return JSON.parse(text.split('\n').at(-1)).items;
}

try {
  assert.equal(process.argv.length, 3);
  const chm = resolve(process.argv[2]);
  const {createCodexSession} = await import('../../integrations/recall-clients/session.mjs');
  await isolated('session-guards', async ({dir, project, env}) => {
    const {state,pins,cli} = await intentFixture(chm,{dir,project,env});
    const other = join(dir, 'other');
    await mkdir(other);
    const config = join(state,'recall.json');
    const {codex_cards} = JSON.parse(await readFile(config,'utf8'));
    const card = name => codex_cards.find(c => c.memory_id === pins.get(name).memory_id);
    // Limit this probe to one local card per task and one independently shared revision.
    const math = card('math');
    const repair = card('react');
    const shared = card('private');
    const path = name => join(dir, name === 'shared' ? 'B/math.md' : 'A/' + name + '.md');
    const notes = {
      math:await readFile(path('math'),'utf8'),
      repair:await readFile(path('react'),'utf8'),
      shared:await readFile(path('shared'),'utf8'),
    };
    async function authorize(allow) {
      const {project:owner,memory_id,version} = shared;
      await writeFile(config, JSON.stringify({
        schema_version:1, projects:[{cwd:project,project:'A'},{cwd:other,project:'B'}],
        codex_cards:[math,repair,shared], global:allow ? [{project:owner,memory_id,version}] : [],
      }));
    }
    const feedback = async () => {
      const rows = [];
      for (const owner of ['A','B']) rows.push(...(await cli('load-status','--project',owner)).items);
      assert.equal(rows.length, pins.size);
      assert.ok(rows.every(i => i.recorded_sessions === 0 && i.authenticated_sessions === 0));
      return {rows, audit:await cli('audit')};
    };
    await authorize(false);
    const before = await feedback();
    const original = process.cwd();
    try {
      process.chdir(project);
      const session = createCodexSession(chm,state);
      function turn(prompt, retained = [], status = 'ok') {
        const reply = session.prepare(prompt, retained);
        counts.turns++;
        assert.equal(reply.status, status);
        assert.equal(typeof reply.additionalContext, 'string');
        assert.doesNotMatch(reply.additionalContext, /fixture|安装插件/);
        assert.equal(new Set(reply.tickets).size, reply.tickets.length);
        const items = reply.additionalContext ? unpack(reply.additionalContext) : [];
        assert.deepEqual(items.map(i => i.ticket).sort(), reply.tickets.filter(t => !retained.includes(t)).sort());
        assert.ok(items.every(i => !('body' in i) && i.harness === 'dsh'));
        counts.suppressed += reply.tickets.length - items.length;
        return {...reply, items};
      }
      function deny(args) {
        const result = session.call(args);
        assert.equal(result.success, false);
        assert.equal(result.contentItems.length, 1);
        assert.equal(result.contentItems[0].type, 'inputText');
        assert.match(result.contentItems[0].text, /^CHM recall · [a-z-]+$/);
        counts.denied++;
      }
      function expand(ticket, expected, body) {
        const result = session.call({ticket});
        assert.equal(result.success, true);
        assert.equal(result.contentItems.length, 1);
        assert.equal(result.contentItems[0].type, 'inputText');
        const items = unpack(result.contentItems[0].text);
        assert.equal(items.length, 1);
        assert.equal(items[0].memory_id, expected.memory_id);
        assert.equal(items[0].version, expected.version);
        assert.equal(items[0].body, body);
        counts.expanded++;
      }

      stage = 'local-only';
      const first = turn(learn);
      assert.equal(first.status, 'ok');
      assert.equal(first.tickets.length, 1);
      assert.equal(first.items[0].memory_id, math.memory_id);
      for (const marker of [shared.memory_id,shared.hint]) assert.ok(!JSON.stringify(first).includes(marker));
      const [ticket] = first.tickets;
      stage = 'forged-arguments';
      for (const args of [{ticket,project:'B'}, {ticket,cwd:other}, {ticket,state}, {ticket,path:path('shared')},
        {ticket:math.memory_id}, {ticket:'--query-stdin'}, {ticket:[ticket]}, {}, null]) deny(args);

      stage = 'retained';
      const same = turn(learn,[ticket]);
      assert.deepEqual(same.tickets,[ticket]);
      assert.equal(same.additionalContext,'');
      expand(ticket,math,notes.math);
      expand(ticket,math,notes.math);
      assert.deepEqual(turn(learn).items,first.items);

      stage = 'switch';
      const changed = turn(fix,[ticket]);
      assert.deepEqual(changed.items.map(i => i.memory_id),[repair.memory_id]);
      deny({ticket});
      expand(changed.tickets[0],repair,notes.repair);
      assert.deepEqual(turn('1 + 1 = ?',changed.tickets,'no-match').tickets,[]);
      deny({ticket:changed.tickets[0]});

      stage = 'grant';
      await authorize(true);
      const active = turn(learn,[ticket]);
      assert.equal(active.tickets.length,2);
      assert.equal(active.items.length,1);
      assert.equal(active.items[0].scope,'global');
      const cross = active.items[0].ticket;
      expand(cross,shared,notes.shared);
      stage = 'revoke';
      await authorize(false);
      deny({ticket:cross});
      await authorize(true);
      deny({ticket:cross}); // A grant returning does not undo the failed read.
      await authorize(false);
      const revoked = turn(learn,active.tickets);
      assert.deepEqual(revoked.tickets,[ticket]);
      assert.equal(revoked.additionalContext,'');
      deny({ticket:cross});

      stage = 'cwd';
      process.chdir(other);
      deny({ticket});
      assert.deepEqual(turn(learn,[],'unmapped').tickets,[]);
      process.chdir(project);
      deny({ticket});
      stage = 'reset';
      turn(learn);
      session.reset();
      deny({ticket});
      turn(learn);
      expand(ticket,math,notes.math);
      assert.deepEqual(await feedback(), before);

      stage = 'revision';
      notes.math = 'mathfixture 新版练习记录。';
      await writeFile(path('math'),notes.math);
      await cli('scan');
      const revised = await feedback();
      deny({ticket});
      assert.deepEqual(turn(learn,[ticket],'no-match').tickets,[]);
      math.version = 2;
      math.hint = '新的练习进度';
      await authorize(false);
      const updated = turn(learn,[ticket]);
      assert.equal(updated.items.length,1);
      assert.notEqual(updated.items[0].ticket,ticket);
      deny({ticket});
      expand(updated.items[0].ticket,math,notes.math);
      stage = 'no-feedback';
      assert.deepEqual(await feedback(), revised);
    } finally {
      process.chdir(original);
    }
  });
  console.log(JSON.stringify({platform:process.platform,passed:true,...counts,feedback_sessions:0}));
} catch {
  console.error(JSON.stringify({stage,passed:false}));
  process.exitCode = 1;
}
