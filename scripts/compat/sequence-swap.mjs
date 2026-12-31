// Hold user text and the project hint fixed. Swap only the saved checklist
// within each language and require both distinct answers for credit.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {isolated} from './common.mjs';
import {sha256,withLocalModel} from './local-model.mjs';
import {pair} from './evaluation/checklist.mjs';
import {contrasts} from './evaluation/inputs.mjs';
import {score,bothCorrect} from './evaluation/scoring.mjs';

// Preserve the programmatic entry points used by existing callers.
export {contrasts,bothCorrect};

async function run() {
  const verifyCopy = process.argv[5] === '--verify-copy';
  assert.equal(process.argv.length,verifyCopy ? 6 : 5);
  const [chm,exe,model] = process.argv.slice(2,5).map(path => resolve(path));
  const groups = await contrasts();
  const rows = [];
  const server_sha256 = await sha256(exe);
  const model_sha256 = await sha256(model);
  await isolated('checklist-swap',paths => withLocalModel(paths,exe,model,async ask => {
    for (const [i,group] of groups.entries()) {
      const measured = [];
      for (const item of i%2 ? [...group].reverse() : group) {
        const result = await pair(chm,item,ask,measured.length%2,{verifyCopy});
        measured.push({id:item.id,...result});
      }
      if (i%2) measured.reverse();
      rows.push(...measured);
      console.error('Measured '+(i+1)+' contrasts');
    }
  }));
  return {platform:process.platform,node:process.version,server_sha256,model_sha256,
    ...(verifyCopy ? {retries:rows.filter(r => r.ordered.initial).length} : {}),
    both_correct:bothCorrect(groups,rows),summary:score(groups.flat(),rows),rows};
}

if (import.meta.main) {
  try { console.log(JSON.stringify(await run(),null,2)); }
  catch { console.error('Checklist swap stopped');process.exitCode = 1; }
}
