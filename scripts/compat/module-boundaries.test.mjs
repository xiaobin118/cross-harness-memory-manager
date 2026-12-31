import assert from 'node:assert/strict';
import {registerHooks} from 'node:module';
import test from 'node:test';

const clients = new URL('../../integrations/recall-clients/',import.meta.url).href;
const client = name => clients+name+'.mjs';
const evaluation = new URL('./evaluation/',import.meta.url).href;
const pure = ['request','generate','current-workflow','scoring'].map(name => evaluation+name+'.mjs');
pure.push(client('delivery'));
const pureBuiltins = ['node:assert/strict','node:util','node:util/types'];

// Every allowed local dependency here has its own rule, including leaf modules.
const allowed = new Map([
  [client('trusted-session'),[client('exchange'),client('read-policy'),...pureBuiltins]],
  [client('exchange'),[client('cli-transport'),...pureBuiltins]],
  [client('cli-transport'),['node:child_process','node:path',...pureBuiltins]],
  [client('read-policy'),pureBuiltins],
  [client('delivery'),pureBuiltins],
]);

function checkBoundaries(edges) {
  for (const [from,deps] of edges) {
    if (!from?.startsWith(clients)) continue;
    const rule = allowed.get(from);
    for (const dep of deps) {
      assert.ok(rule ? rule.includes(dep) : dep.startsWith('node:') || dep.startsWith(clients),
        from+' imports '+dep);
    }
  }
}

// Observe actual ESM resolution, including transitive imports. No source parsing.
test('recall clients stay independent of probes and pure evaluation stays offline',async () => {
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
    for (const url of new Set([...pure,client('task-context'),client('session'),...allowed.keys()])) {
      await import(url);
    }
  } finally { hooks.deregister(); }

  const checked = new Set();
  function check(url) {
    if (checked.has(url)) return;
    checked.add(url);
    for (const dep of edges.get(url) ?? []) {
      assert.ok(pureBuiltins.includes(dep)
        || pure.includes(dep) || ['outcome-check','sequence-check'].some(name =>
          dep === new URL('./'+name+'.mjs',import.meta.url).href),url+' imports '+dep);
      check(dep);
    }
  }
  pure.forEach(check);
  assert.ok(edges.has(client('trusted-session')));
  checkBoundaries(edges);
});

test('reject display and entry points below adapters, even through an allowed dependency',() => {
  for (const name of ['trusted-session','exchange','cli-transport','read-policy']) {
    for (const target of ['presentation','hook','session','task-context','configure']) {
      const edges = new Map([[client(name),[client(target)]]]);
      assert.throws(() => checkBoundaries(edges),{message:client(name)+' imports '+client(target)});
    }
  }
  const indirect = new Map([
    [client('trusted-session'),[client('exchange')]],
    [client('exchange'),[client('cli-transport')]],
    [client('cli-transport'),[client('exchange')]],
  ]);
  assert.throws(() => checkBoundaries(indirect),/cli-transport\.mjs imports .*exchange\.mjs/);
});

test('keep delivery and read policy independent of harnesses, evaluation and CLI access',() => {
  for (const name of ['delivery','read-policy']) {
    for (const dep of [client('hook'),client('cli-transport'),evaluation+'generate.mjs','node:child_process']) {
      assert.throws(() => checkBoundaries(new Map([[client(name),[dep]]])),
        {message:client(name)+' imports '+dep});
    }
  }
});
