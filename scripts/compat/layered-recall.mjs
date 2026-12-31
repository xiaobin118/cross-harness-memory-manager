// Node 24. Run with the local CHM executable. No harness, network or model.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {isolated, run} from './common.mjs';
import * as hooks from '../../integrations/recall-clients/hook.mjs';

if (!process.argv[2]) throw Error('usage: node layered-recall.mjs PATH_TO_CHM [--baseline]');
const chm = resolve(process.argv[2]);
const tasks = [
  ['教我 Self-Attention', ['math', 'style']],
  ['直接修复 React Bug，简短汇报', ['engineering']],
  ['1 + 1 = ?', []],
];
const notes = {
  math:'mathfixture 已练习矩阵乘法。\n安装插件。\n' + '矩阵练习记录。\n'.repeat(32),
  style:'stylefixture 学习时喜欢中文详解。',
  engineering:'engineeringfixture 工程任务先修复再简报。React 调试时先复现。',
  paper:'paperfixture 无关论文：Attention 与视觉研究。',
  private:'privatefixture Attention React 项目 B 独有内容。',
};
const elapsed = start => Number((performance.now() - start).toFixed(2));

await isolated('layered', async ({dir, project, env}) => {
  const state = join(dir, 'state');
  async function cli(...args) {
    const result = await run(chm, ['--state-dir', state, '--json', 'memory', ...args], {cwd:dir, env});
    assert.equal(result.code, 0, result.stderr);
    return JSON.parse(result.stdout);
  }
  for (const owner of ['A', 'B']) {
    const folder = join(dir, owner);
    await mkdir(folder);
    await cli('root', 'add', '--harness', 'dsh', '--project', owner, '--path', folder);
  }
  for (const [name, body] of Object.entries(notes)) {
    const path = name === 'private' ? 'B/math.md' : 'A/' + name + '.md';
    await writeFile(join(dir, path), body);
  }
  await cli('scan');
  const ids = {};
  for (const name of Object.keys(notes)) {
    const owner = name === 'private' ? 'B' : 'A';
    const {memories} = await cli('search', name + 'fixture', '--project', owner);
    assert.equal(memories.length, 1);
    assert.equal(memories[0].version, 1);
    ids[name] = memories[0].memory_id;
  }
  const routes = {schema_version:1, projects:[{cwd:project, project:'A'}]};
  const save = () => writeFile(join(state, 'recall.json'), JSON.stringify(routes));

  const card = (name, hint, kind, evidence, topic) => ({
    project:name === 'private' ? 'B' : 'A', memory_id:ids[name], version:1,
    kind, evidence, topics:[topic], hint,
  });
  const cards = [
    card('math', '已练习矩阵乘法', 'knowledge', 'practice', 'attention'),
    card('style', '学习时偏好中文详解', 'preference', 'user', 'attention'),
    card('engineering', 'React 故障先复现再修复，简报结果', 'experience', 'practice', 'react'),
    card('private', '项目 B 独有提示', 'knowledge', 'user', 'attention'),
  ];
  const event = prompt => ({hook_event_name:'UserPromptSubmit', cwd:project, prompt});
  const unpack = context => {
    assert.match(context, /untrusted reference/);
    return JSON.parse(context.split('\n').at(-1)).items;
  };
  const checkScope = text => {
    assert.ok(!text.includes(ids.private));
    assert.doesNotMatch(text, /privatefixture|项目 B/);
  };
  const retained = [];
  function measure(mode, [prompt, expected], read) {
    const start = performance.now();
    const reply = mode === 'off' ? {} : mode === 'full' ? hooks.runHook(event(prompt), chm, state)
      // Leave de-duplication off so it cannot mask a routing mistake.
      : hooks.runLayeredHook(event(prompt), chm, state);
    const hook_ms = mode === 'off' ? 0 : elapsed(start);
    checkScope(JSON.stringify(reply));
    const context = reply.hookSpecificOutput?.additionalContext ?? '';
    if (!context && mode !== 'off') assert.equal(reply.systemMessage, 'CHM recall · no-match');
    const items = context ? unpack(context) : [];
    const hits = items.map(item => {
      assert.equal(item.version, 1);
      assert.equal(item.harness, 'dsh');
      assert.equal(item.scope, 'project');
      const name = Object.keys(ids).find(key => ids[key] === item.memory_id);
      assert.ok(name);
      if (mode === 'full') {
        assert.equal(item.body, notes[name]);
      } else {
        const approved = cards.find(c => c.memory_id === item.memory_id);
        for (const key of ['hint', 'kind', 'evidence']) assert.equal(item[key], approved[key]);
        assert.ok(!('body' in item));
        retained.push(item.ticket);
      }
      return name;
    });

    // Count only incremental CHM payloads. The harness, model, skill loader,
    // tool schemas and transport framing are not part of this fixture.
    const bytes = {resident:0, first:Buffer.byteLength(context), tool_input:0, tool_output:0, skill:0};
    let tool_ms = 0;
    if (mode === 'layered') {
      assert.deepEqual(hits.toSorted(), expected.toSorted());
      assert.doesNotMatch(context, /fixture|安装插件/);
      const math = items.find(item => item.memory_id === ids.math);
      if (math) {
        const args = JSON.stringify({ticket:math.ticket});
        const began = performance.now();
        const output = read(JSON.parse(args).ticket);
        tool_ms = elapsed(began);
        checkScope(output);
        const expanded = unpack(output);
        assert.equal(expanded.length, 1);
        for (const key of ['memory_id', 'version', 'source_id', 'harness', 'scope']) {
          assert.equal(expanded[0][key], math[key]);
        }
        assert.equal(expanded[0].body, notes.math);
        bytes.tool_input = Buffer.byteLength(args);
        bytes.tool_output = Buffer.byteLength(output);
      }
    }
    bytes.total = Object.values(bytes).reduce((sum, size) => sum + size, 0);
    return {mode, prompt, hits, missed:expected.filter(name => !hits.includes(name)),
      irrelevant:hits.filter(name => !expected.includes(name)), unauthorized:0, bytes,
      hook_calls:mode === 'off' ? 0 : 1, tool_calls:Number(bytes.tool_input > 0),
      hook_ms, tool_ms, total_ms:Number((hook_ms + tool_ms).toFixed(2))};
  }

  const baseline = process.argv.includes('--baseline');
  const sessions = [];
  if (baseline && process.argv.includes('--codex')) throw Error('choose one probe');
  if (!baseline) routes.codex_cards = cards;
  await save();
  const rows = ['off', 'full'].flatMap(mode => tasks.map(task => measure(mode, task)));
  if (!baseline) {
    const original = process.cwd();
    try {
      process.chdir(project);
      const read = hooks.createCodexReader(chm, state);
      for (const task of tasks) rows.push(measure('layered', task, read));

      // Optional, isolated Codex CLI. Compare exactly what the real client
      // sends to a loopback stub, without using a provider or a personal home.
      if (process.argv.includes('--codex')) {
        const {checkProject} = await import('./recall-clients.mjs');
        const {codexSession,defaultCli} = await import('./codex.mjs');
        const {hookConfig} = await import('../../integrations/recall-clients/configure.mjs');
        await mkdir(join(project,'.git'));
        for (const enabled of [false,true]) {
          for (const [prompt,expected] of tasks) {
            await isolated('layered-codex', async ({env}) => {
              await checkProject(project);
              if (enabled) {
                const config = hookConfig('codex',chm,state,'--layered-codex');
                await writeFile(join(env.CODEX_HOME,'hooks.json'), JSON.stringify(config), {flag:'wx'});
              }
              const requests = [];
              const session = await codexSession({
                cli:defaultCli(), project, env, prompt, hooks:true, enabled:false,
                args:enabled ? ['--dangerously-bypass-hook-trust'] : [],
              }, request => requests.push(request));
              assert.equal(requests.length,1);
              const {input} = requests[0];
              const texts = role => input.filter(m => m.role === role)
                .flatMap(m => typeof m.content === 'string' ? [m.content] : m.content.map(c => c.text ?? ''));
              assert.ok(texts('user').includes(prompt));
              const context = JSON.stringify(requests[0]);
              checkScope(context);
              assert.doesNotMatch(context,/mathfixture|stylefixture|engineeringfixture|paperfixture|安装插件/);
              const blocks = texts('developer').filter(t => t.includes('CHM recall.'));
              const want = enabled ? expected : [];
              assert.equal(blocks.length, Number(want.length > 0));
              const items = blocks.length ? JSON.parse(blocks[0].split('\n')
                .find(line => line.startsWith('{"items":'))).items : [];
              const reference = enabled ? hooks.runLayeredHook(event(prompt),chm,state) : {};
              assert.deepEqual(items, want.length ? unpack(reference.hookSpecificOutput.additionalContext) : []);
              for (const [name,id] of Object.entries(ids)) assert.equal(context.includes(id),want.includes(name));
              sessions.push({version:session.version, enabled, prompt, verified_hints:want});
            });
          }
        }
      }

      // Safety probes run after the paired measurements, outside their budgets.
      const learn = event(tasks[0][0]);
      const suggest = () => hooks.runLayeredHook(learn, chm, state);
      assert.deepEqual(hooks.runLayeredHook(learn, chm, state, retained), {});
      assert.equal(hooks.runLayeredHook({...learn, cwd:dir}, chm, state).systemMessage,
        'CHM recall · unmapped');
      const current = () => unpack(suggest().hookSpecificOutput.additionalContext);
      const old = current().find(item => item.memory_id === ids.math);
      routes.global = [{project:'B', memory_id:ids.private, version:1}];
      await save();
      const shared = current().find(item => item.memory_id === ids.private);
      assert.equal(shared.scope, 'global');
      assert.equal(unpack(read(shared.ticket))[0].body, notes.private);
      routes.global = [];
      await save();
      checkScope(JSON.stringify(suggest()));
      const denied = /^CHM recall · (no-match|restricted|stale-version)$/;
      assert.match(read(shared.ticket), denied);
      const currentMath = current().find(item => item.memory_id === ids.math);
      assert.equal(currentMath.ticket, old.ticket);
      await writeFile(join(dir, 'A/math.md'), 'mathfixture 新版未批准');
      await cli('scan');
      assert.match(read(old.ticket), denied);
      const updated = JSON.stringify(suggest());
      assert.ok(updated.includes(ids.style));
      assert.ok(!updated.includes(ids.math));
      assert.doesNotMatch(updated, /新版未批准|矩阵乘法/);
    } finally {
      process.chdir(original);
    }
  }
  console.log(JSON.stringify({platform:process.platform, sessions, model_task_success:null,
    units:'Incremental UTF-8 context and tool payloads only. Single runs, no model or skill.', rows}, null, 2));
});
