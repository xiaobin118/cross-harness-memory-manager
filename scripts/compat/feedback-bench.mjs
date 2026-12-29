// Node 24. Measure one signed observation in a large, synthetic read model.
// No existing database or harness path is accepted.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {generateKeyPairSync, randomUUID, sign} from 'node:crypto';
import {once} from 'node:events';
import {mkdir, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {createInterface} from 'node:readline';
import {DatabaseSync} from 'node:sqlite';
import {isolated, run} from './common.mjs';

const exe = resolve(process.argv[2]);
const sizes = [1, 1000, 10000];
const warmup = 5;
const samples = 50;

function seed(db, total) {
  // Unrelated rows share the fixture's event pointer. Only the real endpoint
  // is ever submitted. This fixture is exclusively for selected-ID queries.
  db.exec('BEGIN');
  const addRevision = db.prepare(
    'INSERT INTO revisions SELECT ?,version,scope,body,position FROM revisions WHERE rowid=1');
  const addBinding = db.prepare(
    'INSERT INTO bindings(binding_id,memory_id,source_id,root_id,relative_path,baseline,' +
    'version,position,last_body,last_action,last_head) SELECT ?,?,?,root_id,?,baseline,' +
    'version,position,last_body,last_action,last_head FROM bindings WHERE rowid=1');
  for (let i=1; i<total; i++) {
    const id = i.toString(16).padStart(64,'0');
    assert.equal(addRevision.run(id).changes,1);
    assert.equal(addBinding.run(id,id,id,i+'.md').changes,1);
  }
  db.exec('COMMIT');
  assert.equal(db.prepare('SELECT count(*) AS n FROM bindings').get().n,total);
}

function summarize(values) {
  values.sort((a,b) => a-b);
  return {p50_us:values[24],p95_us:values[47]};
}

async function measure(total) {
  return isolated('bench', async ({dir,project,env}) => {
    const root = join(project,'notes');
    const state = join(dir,'state');
    await mkdir(root);
    await writeFile(join(root,'bench.md'),'Synthetic memory');
    const args = sub => ['--state-dir',state,'--json','memory',...sub,'--project','bench'];
    async function cli(sub) {
      const result = await run(exe,args(sub),{env,cwd:project});
      assert.equal(result.code,0);
      return JSON.parse(result.stdout);
    }
    const {root:{id}} = await cli(['root','add','--harness','dsh','--path',root]);
    await cli(['scan']);
    const {items:[{memory_id,source_id,version,binding_position}]} = await cli(['load-status']);
    const {privateKey,publicKey} = generateKeyPairSync('ed25519');
    const hex = Buffer.from(publicKey.export({format:'jwk'}).x,'base64url').toString('hex');
    const {agent:{agent_id}} = await cli(['agent','grant','--root',id,'--public-key',hex]);
    const db = new DatabaseSync(join(state,'memory.sqlite3'));
    let dbBytes;
    try {
      seed(db,total);
      dbBytes = db.prepare('SELECT page_count*page_size AS n FROM pragma_page_count,pragma_page_size').get().n;
    } finally {
      db.close();
    }

    const child = spawn(exe,args(['evidence','serve']),{cwd:project,env,windowsHide:true});
    const done = once(child,'close');
    const timer = setTimeout(() => child.kill('SIGKILL'),120000);
    const lines = createInterface({input:child.stdout,crlfDelay:Infinity})[Symbol.asyncIterator]();
    const inserted = [], retry = [];
    child.stdin.on('error',()=>{});
    child.stderr.resume();
    try {
      for (let sequence=1; sequence<=warmup+samples; sequence++) {
        const report = {schema_version:1,producer:'external',session_id:randomUUID(),
          observations:[{memory_id,source_id,version,binding_position,kind:'tool-read'}]};
        const payload = JSON.stringify({schema_version:1,project:'bench',agent_id,sequence,report});
        const signature = sign(null,Buffer.from('chm-evidence-v1\n'+payload),privateKey).toString('hex');
        const frame = JSON.stringify({payload,signature})+'\n';
        for (const timings of [inserted,retry]) {
          const start = process.hrtime.bigint();
          child.stdin.write(frame);
          const line = await lines.next();
          const us = Number((process.hrtime.bigint()-start)/1000n);
          assert(!line.done);
          assert.equal(JSON.parse(line.value).receipt.inserted,timings===inserted ? 1 : 0);
          if (sequence>warmup) timings.push(us);
        }
      }
      child.stdin.end();
      assert.equal((await done)[0],0);
      return {bindings:total,dbBytes,insert:summarize(inserted),retry:summarize(retry)};
    } finally {
      if (child.exitCode===null) child.kill('SIGKILL');
      clearTimeout(timer);
      await done;
    }
  });
}

const rows = [];
for (const size of sizes) rows.push(await measure(size));
console.log(JSON.stringify({warmup,samples,rows}));
