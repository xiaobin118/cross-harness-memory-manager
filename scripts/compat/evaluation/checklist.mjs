import assert from 'node:assert/strict';
import {isolated} from '../common.mjs';
import {intentFixture} from '../intent-fixture.mjs';
import {generate} from './generate.mjs';
import {artifactRequest} from './request.mjs';
import {repairAliases} from '../../../integrations/recall-clients/ordered.mjs';
import {createTaskContext} from '../../../integrations/recall-clients/task-context.mjs';

const stepAliases = repairAliases();

export async function pair(chm,{prompt,record},ask,reverse,{verifyCopy=false}={}) {
  return isolated('checklist',async paths => {
    const {state,pins} = await intentFixture(chm,paths,{details:{react:record+' '}});
    const cwd = process.cwd();
    try {
      process.chdir(paths.project);
      const rows = {};
      let control;
      for (const arm of reverse ? ['ordered','raw'] : ['raw','ordered']) {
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
        const row = {delivered};
        if (note?.steps) row.evidence = note.steps;
        if (ask) {
          const request = artifactRequest({type:'workflow',prompt},references);
          if (arm === 'ordered') assert.doesNotMatch(JSON.stringify(request),/安装插件|intentfixture/);
          Object.assign(row,await generate(request,ask,verifyCopy ? note?.steps : undefined));
        }
        rows[arm] = row;
      }
      return rows;
    } finally {
      process.chdir(cwd);
    }
  });
}
