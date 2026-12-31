// Score only complete paired trials. No source text or model output is copied to the report.
const arms = ['off','full','hints','on_demand'];
const counters = ['prompt_tokens','completion_tokens','request_bytes','response_bytes'];

function labels(values) {
  if (!Array.isArray(values) || values.some(v => typeof v !== 'string' || !v.trim())) {
    throw Error('invalid labels');
  }
  return new Set(values);
}

function score(row) {
  if (!arms.includes(row.arm) || !(typeof row.id === 'string' && row.id.trim())
      || !Number.isSafeInteger(row.repeat) || row.repeat < 0
      || !(row.error === null || typeof row.error === 'string')) throw Error('invalid trial');
  if (!Number.isFinite(row.ms) || row.ms < 0 || ['reads',...counters].some(
    key => !Number.isSafeInteger(row[key]) || row[key] < 0)) throw Error('invalid cost');
  const actual = labels(row.actual);
  const expected = labels(row.expected);
  const supported = labels(row.supported);
  const wrong = actual.difference(expected).size;
  const missed = expected.difference(actual).size;
  return {row,expected,wrong,missed,unsupported:actual.difference(supported).size,
    passed:row.error === null && wrong === 0 && missed === 0};
}

function aggregate(trials) {
  const sum = fn => trials.reduce((n,t) => n + fn(t),0);
  const times = trials.map(t => t.row.ms).sort((a,b) => a-b);
  const percentile = p => times[Math.ceil(p*times.length)-1];
  const rescued = sum(t => t.passed && !t.baseline);
  const regressed = sum(t => !t.passed && t.baseline);
  const costs = Object.fromEntries(counters.map(key => [key,sum(t => t.row[key])]));
  return {
    tasks:trials.length,passed:sum(t => t.passed),rescued,regressed,
    grounded_passed:sum(t => t.passed && t.unsupported === 0),
    empty_task_disclosures:sum(t => t.expected.size === 0 && (t.row.visible ?? []).length > 0),
    net_pp:Number((100*(rescued-regressed)/trials.length).toFixed(2)),
    unsupported:sum(t => t.unsupported),wrong_additions:sum(t => t.wrong),missed:sum(t => t.missed),
    errors:sum(t => t.row.error !== null),timeouts:sum(t => t.row.error === 'timeout'),
    // A refused read ends the trial before another model request.
    model_calls:sum(({row}) => row.error === 'denied' ? 1 : 1 + row.reads),
    tool_calls:sum(t => t.row.reads),...costs,
    total_tokens:costs.prompt_tokens+costs.completion_tokens,
    total_bytes:costs.request_bytes+costs.response_bytes,
    total_ms:Number(sum(t => t.row.ms).toFixed(3)),p50_ms:percentile(.5),p95_ms:percentile(.95),
  };
}

export function summarize(rows) {
  if (!Array.isArray(rows) || !rows.length) throw Error('no trials');
  const groups = new Map();
  for (const row of rows) {
    const trial = score(row);
    const key = JSON.stringify([row.id,row.repeat]);
    if (!groups.has(key)) groups.set(key,new Map());
    const group = groups.get(key);
    if (group.has(row.arm)) throw Error('duplicate arm');
    group.set(row.arm,trial);
  }
  const byArm = Object.fromEntries(arms.map(arm => [arm,[]]));
  for (const group of groups.values()) {
    if (group.size !== arms.length) throw Error('incomplete trial');
    const off = group.get('off');
    for (const [arm,trial] of group) {
      if (trial.expected.size !== off.expected.size || !trial.expected.isSubsetOf(off.expected)) {
        throw Error('inconsistent expected labels');
      }
      byArm[arm].push({...trial,baseline:off.passed});
    }
  }
  return Object.fromEntries(arms.map(arm => [arm,aggregate(byArm[arm])]));
}
