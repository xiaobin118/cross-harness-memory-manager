import assert from 'node:assert/strict';
import {registerHooks} from 'node:module';
import test from 'node:test';

// Observe actual ESM resolution, including transitive imports. No source parsing.
test('recall clients stay independent of probes and pure evaluation stays offline',async () => {
  const clients = new URL('../../integrations/recall-clients/',import.meta.url).href;
  const evaluation = new URL('./evaluation/',import.meta.url).href;
  const pure = ['request','generate','current-workflow','scoring'].map(name => evaluation+name+'.mjs');
  pure.push(clients+'delivery.mjs');
  const edges = new Map();
  const hooks = registerHooks({
    resolve(specifier,context,next) {
      const result = next(specifier,context);
      const from = context.parentURL;
      if (!edges.has(from)) edges.set(from,new Set());
      edges.get(from).add(result.url);
      return result;
    },
  });
  try {
    for (const url of [...pure,clients+'task-context.mjs',clients+'session.mjs']) await import(url);
  } finally { hooks.deregister(); }

  const checked = new Set();
  function check(url) {
    if (checked.has(url)) return;
    checked.add(url);
    for (const dep of edges.get(url) ?? []) {
      assert.ok(['node:assert/strict','node:util','node:util/types'].includes(dep)
        || pure.includes(dep) || ['outcome-check','sequence-check'].some(name =>
          dep === new URL('./'+name+'.mjs',import.meta.url).href),url+' imports '+dep);
      check(dep);
    }
  }
  pure.forEach(check);
  assert.ok(edges.has(clients+'trusted-session.mjs'));
  for (const [from,deps] of edges) {
    if (!from?.startsWith(clients)) continue;
    for (const dep of deps) assert.ok(dep.startsWith('node:') || dep.startsWith(clients),from+' imports '+dep);
  }
});
