// Compare the first answer with one bounded recheck on the same task.
// Abort BEFORE inference if any prior body or unexpected hint was delivered.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {isolated} from './common.mjs';
import {withLocalModel,sha256} from './local-model.mjs';
import {currentCases} from './evaluation/inputs.mjs';
import {pair} from './evaluation/checklist.mjs';
import {score,scoreArm} from './evaluation/scoring.mjs';

async function run() {
  const audit = process.argv[3] === '--audit';
  const strategy = new Map([['--counts','counts'],['--direct','direct']]).get(process.argv[5]) ?? 'position';
  assert.equal(process.argv.length,audit ? 4 : strategy === 'position' ? 5 : 6);
  const [chm,exe,model] = process.argv.slice(2,5).map(p => resolve(p));
  const inputs = await currentCases();
  const rows = [];
  async function measure(ask) {
    for (const {id,prompt,record,mode} of inputs) {
      console.error('Measuring '+id);
      const {ordered} = await pair(chm,{prompt,record},ask,false,{current:mode,strategy});
      assert.equal(ordered.delivered,mode,id);
      const {initial,...final} = ordered;
      const raw = initial ? {delivered:ordered.delivered,...initial} : final;
      rows.push(strategy === 'direct' ? {id,ordered} : {id,raw,ordered});
    }
  }
  if (audit) {
    await measure();
    return rows.map(({id,ordered}) => ({id,...ordered}));
  }
  const server_sha256 = await sha256(exe);
  const model_sha256 = await sha256(model);
  await isolated('current-model',paths => withLocalModel(paths,exe,model,measure));
  const metadata = {platform:process.platform,node:process.version,server_sha256,model_sha256};
  if (strategy === 'direct') return {...metadata,summary:scoreArm(inputs,rows,'ordered'),rows};
  return {...metadata,
    retries:rows.filter(r => r.ordered.initial).length,
    regression:score(inputs.slice(0,4),rows.slice(0,4)),fresh:score(inputs.slice(4),rows.slice(4)),rows};
}

if (import.meta.main) {
  try { console.log(JSON.stringify(await run(),null,2)); }
  catch (error) { console.error('Current task evaluation stopped',error.code ?? 'unknown');process.exitCode = 1; }
}
