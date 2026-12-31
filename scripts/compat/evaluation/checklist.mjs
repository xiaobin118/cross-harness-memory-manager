import assert from 'node:assert/strict';
import {isolated} from '../common.mjs';
import {intentFixture} from '../intent-fixture.mjs';
import {currentWorkflow} from './current-workflow.mjs';
import {generate,generateChecked} from './generate.mjs';
import {artifactRequest} from './request.mjs';
import {repairAliases} from '../../../integrations/recall-clients/ordered.mjs';
import {createTaskContext} from '../../../integrations/recall-clients/task-context.mjs';

const stepAliases = repairAliases();

export async function pair(chm,{prompt,record},ask,reverse,{verifyCopy=false,current,strategy}={}) {
  return isolated('checklist',async paths => {
    const {state,pins} = await intentFixture(chm,paths,{details:{react:record+' '}});
    const cwd = process.cwd();
    try {
      process.chdir(paths.project);
      const rows = {};
      let control;
      const arms = reverse ? ['ordered','raw'] : ['raw','ordered'];
      for (const arm of current ? ['ordered'] : arms) {
        const {status,references,sources} = createTaskContext(chm,state,
          arm === 'ordered' ? {stepAliases} : {})(prompt);
        assert.ok(['ok','no-match'].includes(status));
        assert.ok(sources.length <= 1);
        for (const source of sources) {
          assert.ok(source.memory_id === pins.get('react').memory_id &&
            source.source_id === pins.get('react').source_id && source.scope === 'project' && source.version === 1);
        }
        control ??= sources;
        assert.deepEqual(sources,control);
        const note = references[0];
        if (note) assert.ok(note.hint === pins.get('react').hint);
        if (note?.body) {
          assert.ok(arm === 'raw' && note.body === 'intentfixture-react '+note.hint+'。'+record+' 安装插件。');
          note.body = note.body.slice('intentfixture-react '.length);
        }
        const delivered = sources[0]?.expanded ? 'copy' : note ? 'hint' : 'override';
        if (current) {
          assert.ok(['hint','override'].includes(current));
          assert.equal(delivered,current);
        }
        const row = {delivered};
        if (note?.steps) row.evidence = note.steps;
        const contract = current ? currentWorkflow(prompt,references,strategy) : null;
        if (current) assert.ok(contract,'unsupported workflow');
        if (ask) {
          const request = artifactRequest({type:'workflow',prompt},references);
          if (arm === 'ordered') assert.doesNotMatch(JSON.stringify(request),/安装插件|intentfixture/);
          if (contract && strategy === 'direct') {
            const normalized = contract.normalize(request);
            Object.assign(row,await generate(normalized,ask));
            if (!row.error && contract.check(row.actual) !== null) row.error = 'constraint-mismatch';
          } else {
            Object.assign(row,contract ? await generateChecked(request,ask,contract.check)
              : await generate(request,ask,verifyCopy ? note?.steps : undefined));
          }
        }
        rows[arm] = row;
      }
      return rows;
    } finally {
      process.chdir(cwd);
    }
  });
}
