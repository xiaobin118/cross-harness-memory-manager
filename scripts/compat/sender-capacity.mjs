// Exercise actual CLI delivery with a full project and a pending encrypted frame.
import assert from 'node:assert/strict';
import {generateKeyPairSync, randomBytes, randomUUID} from 'node:crypto';
import {mkdir, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {DatabaseSync} from 'node:sqlite';
import {createSender, openSender} from '../../integrations/node/feedback-sender.mjs';
import {cliTransport, cliTerminationTransport} from '../../integrations/node/cli-transport.mjs';
import {isolated, run} from './common.mjs';

const exe = resolve(process.argv[2]);
const name = '容量-验证';
let stage = 'setup';
try {
  const result = await isolated('capacity',async ({dir,project,env}) => {
    const root = join(project,'notes');
    const stateDir = join(dir,'state');
    const directory = join(dir,'sender');
    await mkdir(directory,{mode:0o700});
    await mkdir(root);
    await writeFile(join(root,'local.md'),'Synthetic capacity test');
    async function cli(...args) {
      const out = await run(exe,['--state-dir',stateDir,'--json','memory',
        ...args,'--project',name],{env,cwd:project});
      assert.equal(out.code,0);
      return JSON.parse(out.stdout);
    }
    await cli('root','add','--harness','dsh','--path',root);
    await cli('scan');
    const {items:[{memory_id,source_id,version,binding_position,root_id}]} = await cli('load-status');
    const {publicKey,privateKey} = generateKeyPairSync('ed25519');
    const key = Buffer.from(publicKey.export({format:'jwk'}).x,'base64url').toString('hex');
    const {agent:{agent_id}} = await cli('agent','grant','--root',root_id,'--public-key',key);
    const config = {directory,privateKey,storageKey:randomBytes(32),project:name,agentId:agent_id};
    const transport = cliTransport({exe,stateDir,project:name,env});
    const report = () => ({schema_version:1,producer:'external',session_id:randomUUID(),
      observations:[{memory_id,source_id,version,binding_position,kind:'tool-read'}]});
    const capacity = async () => (await cli('evidence','capacity')).capacity;
    const sender = createSender(config);
    let first;
    try {
      sender.stage(report());
      first = await sender.deliver(transport);
      assert.equal(first.inserted,1);
      stage = 'fill';
      const db = new DatabaseSync(join(stateDir,'memory.sqlite3'));
      try {
        // Fill only this synthetic fixture with unsigned observations.
        db.exec('WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<4095) '+
          'INSERT INTO load_evidence(scope,session_ref,producer,memory_id,source_id,version,binding_position,kind) '+
          "SELECT scope,printf('%064x',i),producer,memory_id,source_id,version,binding_position,kind "+
          'FROM load_evidence CROSS JOIN n WHERE agent_id IS NOT NULL');
      } finally {
        db.close();
      }
      stage = 'refuse';
      assert.equal((await capacity()).remaining,0);
      sender.stage(report());
      await assert.rejects(sender.deliver(transport),{message:'evidence-full'});
      const stuck = sender.checkpoint();
      const manager = cliTerminationTransport({exe,stateDir,project:name,env},stuck.pendingDigest);
      await assert.rejects(sender.deliver(manager),{message:'not-stale'});
      assert.deepEqual(sender.checkpoint(),stuck);
      assert.equal((await capacity()).remaining,0);
    } finally {
      sender.close();
    }
    stage = 'retry';
    const resumed = openSender(config);
    try {
      assert.deepEqual(resumed.status(),{lastSequence:1,pendingSequence:2});
      assert.equal((await cli('agent','list')).items[0].last_seq,1);
      // Only the synthetic test operator explicitly forgets the first session.
      await cli('evidence','forget','--session',first.session_ref);
      const available = await capacity();
      assert.equal(available.remaining,1);
      const receipt = await resumed.deliver(transport);
      assert.equal(receipt.inserted,1);
      assert.deepEqual(resumed.status(),{lastSequence:2,pendingSequence:null});
      const final = await capacity();
      assert.equal(final.active,4096);
      assert.equal(final.remaining,0);
      assert.equal((await cli('agent','list')).items[0].last_seq,2);
      return {refusal:'evidence-full',pendingAfterReopen:2,slotReleased:available.remaining,
        retriedInserted:receipt.inserted,finalSequence:2,capacity:final,passed:true};
    } finally {
      resumed.close();
    }
  });
  console.log(JSON.stringify(result));
} catch {
  console.error(JSON.stringify({stage,passed:false}));
  process.exitCode = 1;
}
