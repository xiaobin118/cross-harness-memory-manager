// Compare the same authorized note as prose or typed steps. No generated action is run.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {isolated} from './common.mjs';
import {withLocalModel,sha256} from './local-model.mjs';
import {evaluate} from './sequence-check.mjs';
import {cases} from './evaluation/inputs.mjs';
import {pair} from './evaluation/checklist.mjs';
import {score} from './evaluation/scoring.mjs';

// Preserve the programmatic entry points used by existing callers.
export {cases,pair,score};

async function probe() {
  const audit = process.argv[3] === '--audit';
  assert.equal(process.argv.length,audit ? 4 : 5);
  const [chm,exe,model] = process.argv.slice(2).map(p => resolve(p));
  const inputs = await cases();
  const rows = [];
  async function run(ask) {
    for (const [i,{id,prompt,record}] of inputs.entries()) {
      const result = await pair(chm,{prompt,record},ask,i%2);
      rows.push({id,...result});
      if (ask) console.error('Measured '+rows.length+' pairs');
    }
  }
  if (audit) {
    await run();
    const checks = rows.map(({id,ordered},i) => ({id,...ordered,matched:ordered.delivered === inputs[i].mode &&
      (inputs[i].mode !== 'copy' || evaluate({steps:ordered.evidence},inputs[i].expected).passed)}));
    if (checks.some(r => !r.matched)) process.exitCode = 1;
    return checks;
  }
  const server_sha256 = await sha256(exe);
  const model_sha256 = await sha256(model);
  await isolated('sequence-model',paths => withLocalModel(paths,exe,model,run));
  return {platform:process.platform,node:process.version,server_sha256,model_sha256,
    fresh:score(inputs.slice(0,8),rows.slice(0,8)),regression:score(inputs.slice(8),rows.slice(8)),rows};
}

if (import.meta.main) {
  try { console.log(JSON.stringify(await probe(),null,2)); }
  catch { console.error('Sequence evaluation stopped');process.exitCode = 1; }
}
