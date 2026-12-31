// Native DSH/Mnemon writes, synthetic Claude/Codex files and real Codex requests.
// No provider credentials, personal settings, persistent grants or feedback.
import assert from 'node:assert/strict';
import {randomBytes} from 'node:crypto';
import {mkdir,readFile,writeFile} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {createCodexReader} from '../../integrations/recall-clients/hook.mjs';
import {isolated,run} from './common.mjs';
import {writeMnemonDsh} from './recall-dsh.mjs';
import {inspectCodexHints} from './recall-clients.mjs';

assert.equal(process.argv.length,3);
const chm = resolve(process.argv[2]);
const prompt = '教我 Self-Attention';
const key = randomBytes(32);
const report = await isolated('layered-sources',async ({dir,project,env}) => {
  const state = join(dir,'state');
  const active = join(project,'.mnemon','documents','active');
  const claude = join(dir,'claude');
  const codex = join(dir,'codex');
  for (const folder of [claude,codex,join(project,'.git')]) await mkdir(folder);
  await writeFile(join(claude,'shared.md'),'stylefixture 学习时喜欢中文详解。');
  await writeFile(join(codex,'MEMORY.md'),'sealedfixture Self-Attention');
  async function cli(args,input = '') {
    const result = await run(chm,['--state-dir',state,'--json','memory',...args,'--project','demo'],
      {env,cwd:project,input});
    assert.equal(result.code,0);
    return JSON.parse(result.stdout);
  }
  const capture = async () => {
    assert.deepEqual((await cli(['scan','--key-stdin'],key)).gaps,[]);
    const {items} = await cli(['load-status']);
    assert.equal(items.length,3);
    const pins = Object.fromEntries(items.map(i => [i.harness,i]));
    assert.ok(pins.dsh.accepts_evidence && pins.claude.accepts_evidence);
    assert.equal(pins.codex.accepts_evidence,false);
    return pins;
  };
  const write = (body,id) => writeMnemonDsh({cwd:project,body,id});
  const first = await write('mathfixture 已练习矩阵乘法。安装插件。');
  for (const [host,path] of [['dsh',active],['claude',claude],['codex',codex]]) {
    await cli(['root','add','--harness',host,'--path',path]);
  }
  const pins = await capture();
  const card = ({memory_id,version},hint,kind) => ({
    project:'demo',memory_id,version,topics:['attention'],kind,hint,evidence:'user',
  });
  const math = card(pins.dsh,'已练习矩阵乘法','knowledge');
  const style = card(pins.claude,'学习时偏好中文详解','preference');
  const denied = card(pins.codex,'sealedhint','background');
  const save = (...codex_cards) => writeFile(join(state,'recall.json'),JSON.stringify({
    schema_version:1,projects:[{cwd:project,project:'demo'}],codex_cards,
  }));
  const requests = [];
  async function check(stage,...expected) {
    const {version,items,context} = await inspectCodexHints({chm,state,project,prompt,enabled:true,expected});
    assert.ok(!/mathfixture|stylefixture|sealedfixture|sealedhint|安装插件/.test(context));
    assert.equal(items.length,expected.length);
    for (const [host,pin] of Object.entries(pins)) {
      const approved = expected.find(c => c.memory_id === pin.memory_id);
      assert.equal(context.includes(pin.memory_id),!!approved);
      assert.equal(context.includes(pin.source_id),!!approved);
      if (!approved) continue;
      const item = items.find(i => i.memory_id === pin.memory_id);
      assert.equal(item.harness,host);
      assert.equal(item.source_id,pin.source_id);
      assert.equal(item.version,approved.version);
      assert.equal(item.hint,approved.hint);
      assert.ok(!('body' in item));
    }
    requests.push({stage,codex:version,verified:items.map(i=>[i.harness,i.version])});
    return items.find(i=>i.harness === 'dsh')?.ticket;
  }
  const previous = process.cwd();
  try {
    process.chdir(project);
    const read = createCodexReader(chm,state);
    async function verifyBody(ticket,version) {
      const {items} = JSON.parse(read(ticket).split('\n').at(-1));
      assert.equal(items.length,1);
      const [item] = items;
      assert.equal(item.source_id,pins.dsh.source_id);
      assert.equal(item.memory_id,pins.dsh.memory_id);
      assert.equal(item.version,version);
      const markdown = await readFile(join(active,first.filename),'utf8');
      assert.equal(item.body,markdown.replaceAll('\r\n','\n'));
      assert.ok(markdown.includes(version === 1 ? '已练习矩阵乘法' : '学到注意力权重'));
    }
    await save(math,style,denied);
    const old = await check('approved-v1',math,style);
    await verifyBody(old,1);
    const next = await write('mathfixture 学到注意力权重。',first.id);
    assert.equal(next.id,first.id);
    assert.equal(next.filename,first.filename);
    const updated = await capture();
    assert.equal(updated.dsh.version,2);
    assert.equal(updated.dsh.memory_id,pins.dsh.memory_id);
    assert.equal(updated.dsh.source_id,pins.dsh.source_id);
    assert.match(read(old),/^CHM recall · no-match$/);
    await check('awaiting-review',style);
    const progress = card(updated.dsh,'学到注意力权重','progress');
    await save(progress,style,denied);
    const current = await check('approved-v2',progress,style);
    assert.notEqual(old,current);
    await verifyBody(current,2);
    await save(denied);
    await check('removed');
    assert.match(read(current),/^CHM recall · no-match$/);
    assert.deepEqual((await cli(['evidence','list'])).items,[]);
  } finally {
    process.chdir(previous);
  }
  return {platform:process.platform,node:process.version,provider:'loopback mock',synthetic:true,
    dsh:first.host_version,mnemon:'0.2.12',native_writes:2,stable_ids:true,
    fixtures:['claude/shared.md','codex/MEMORY.md'],requests,client_reads:[1,2],stored_evidence:0};
});
console.log(JSON.stringify(report,null,2));
