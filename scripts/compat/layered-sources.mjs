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
  const invoke = (args,input = '') => run(chm,
    ['--state-dir',state,'--json','memory',...args,'--project','demo'],{env,cwd:project,input});
  async function cli(args,input) {
    const result = await invoke(args,input);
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
  const config = join(state,'recall.json');
  const routes = {schema_version:1,projects:[{cwd:project,project:'demo'}]};
  const command = ['agent','cards','--edit-stdin'];
  const proposal = ({project,...fields}) => JSON.stringify({action:'set',...fields});
  const reviews = [];
  async function review(before,after) {
    const {memory_id,version} = after ?? before;
    const input = after ? proposal(after) : JSON.stringify({action:'remove',memory_id,version});
    const original = await readFile(config);
    const {cards:preview} = await cli(command,input);
    assert.deepEqual(await readFile(config),original);
    assert.equal(preview.applied,false);
    assert.equal(preview.global,false);
    assert.ok(preview.token);
    function metadata(item,expected) {
      if (!expected) return assert.equal(item,null);
      for (const field of ['memory_id','version','kind','evidence','topics']) {
        assert.deepEqual(item[field],expected[field]);
      }
    }
    metadata(preview.before,before);
    assert.ok(!preview.before || !('hint' in preview.before));
    metadata(preview.after,after);
    if (after) assert.equal(preview.after.hint,after.hint);
    const result = await cli([...command,'--apply',preview.token],input);
    assert.equal(result.cards.applied,true);
    const {cards:{items}} = await cli(['agent','cards']);
    assert.ok(items.every(item => !('hint' in item) && item.global === false));
    const matches = items.filter(item => item.memory_id === memory_id);
    assert.equal(matches.length,Number(!!after));
    metadata(matches[0] ?? null,after);
    reviews.push({action:after ? 'set' : 'remove',kind:(after ?? before).kind,version});
  }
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
    await writeFile(config,JSON.stringify(routes));
    const refusal = await invoke(command,proposal(denied));
    assert.ok(refusal.code > 0);
    assert.doesNotMatch(refusal.stdout + refusal.stderr,/sealedhint|sealedfixture/);
    assert.deepEqual(JSON.parse(await readFile(config,'utf8')),routes);
    // A manually planted annotation must not bypass the independent read guard.
    await writeFile(config,JSON.stringify({...routes,codex_cards:[denied]}));
    await review(null,math);
    await review(null,style);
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
    await review(math,progress);
    const current = await check('approved-v2',progress,style);
    assert.notEqual(old,current);
    await verifyBody(current,2);
    const corrected = {...progress,hint:'下次从注意力权重继续'};
    await review(progress,corrected);
    const revised = await check('corrected-v2',corrected,style);
    assert.notEqual(revised,current);
    assert.match(read(current),/^CHM recall · no-match$/);
    await verifyBody(revised,2);
    await review(corrected,null);
    await review(style,null);
    assert.deepEqual(JSON.parse(await readFile(config,'utf8')).codex_cards,[denied]);
    await check('removed');
    assert.match(read(revised),/^CHM recall · no-match$/);
    assert.deepEqual((await cli(['evidence','list'])).items,[]);
  } finally {
    process.chdir(previous);
  }
  return {platform:process.platform,node:process.version,provider:'loopback mock',synthetic:true,
    dsh:first.host_version,mnemon:'0.2.12',native_writes:2,stable_ids:true,
    fixtures:['claude/shared.md','codex/MEMORY.md'],reviews,sealed_refused:true,
    requests,client_reads:[1,2,2],stored_evidence:0};
});
console.log(JSON.stringify(report,null,2));
