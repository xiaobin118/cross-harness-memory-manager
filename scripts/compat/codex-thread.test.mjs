// Validate the native tool boundary without launching Codex.
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {createCodexSession} from '../../integrations/recall-clients/session.mjs';
import {isolated} from './common.mjs';
import {withThread} from './codex-thread.mjs';

test('only a single deferred chm_read in the chm namespace is accepted',async () => {
  const {tool,deferredTool:group} = createCodexSession('unused','unused');
  const [fn] = group.tools;
  await isolated('thread-guards',async ({env,project}) => {
    for (const bad of [
      {...tool,namespace:'chm'}, {...tool,deferLoading:true},
      {...group,name:'other'}, {...group,tools:[fn,fn]}, {...group,tools:[]},
      {...group,tools:[{...fn,name:'other'}]}, {...group,tools:[{...fn,deferLoading:false}]},
      {...group,tools:[{...fn,namespace:'other'}]},
    ]) {
      await assert.rejects(withThread({env,project,url:'http://127.0.0.1:1',tool:bad}),/invalid probe/);
    }
  });
});
