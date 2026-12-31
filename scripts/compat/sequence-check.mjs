import {workflowShape} from './outcome-check.mjs';

// One reproduction, one repair, and bounded test runs on either side.
// Only inspect the action strings. Never interpret them as commands.
function valid(value) {
  if (!workflowShape(value,6)) return false;
  const {steps} = value;
  const fix = steps.indexOf('fix');
  const before = fix - 1;
  const after = steps.length - fix - 1;
  return steps[0] === 'reproduce' && before >= 0 && before <= 2 && after >= 1 && after <= 3
    && steps.every((action,index) => index === 0 || index === fix || action === 'test');
}

export function evaluate(actual,expected) {
  if (!valid(actual) || !valid(expected)) return {passed:false,valid:false,reason:'invalid'};
  const delta = actual.steps.length - expected.steps.length;
  if (delta) return {passed:false,valid:true,reason:delta < 0 ? 'missing' : 'extra'};
  if (actual.steps.some((action,i) => action !== expected.steps[i])) {
    return {passed:false,valid:true,reason:'order'};
  }
  return {passed:true,valid:true,reason:'ok'};
}
