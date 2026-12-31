// Treat generated JSON only as bounded data. The verifier performs all actions
// locally on synthetic operands, a virtual clock or an in-memory bug state.
import {isProxy} from 'node:util/types';

function fields(value, keys, array = false) {
  if (value === null || typeof value !== 'object' || isProxy(value)
      || Object.getPrototypeOf(value) !== (array ? Array.prototype : Object.prototype)
      || Array.isArray(value) !== array || Reflect.ownKeys(value).length !== keys.length + Number(array)) {
    return false;
  }
  return keys.every(key => {
    const field = Object.getOwnPropertyDescriptor(value,key);
    return field?.enumerable && Object.hasOwn(field,'value');
  });
}

const integer = (n,min,max) => Number.isInteger(n) && n >= min && n <= max;
const dimensions = ['rows','inner','cols'];
function matrixShape(value) {
  return fields(value,dimensions) && dimensions.every(key => integer(value[key],1,64));
}

function multiply(actual, expected) {
  if (!matrixShape(actual) || !matrixShape(expected)) return false;
  const {rows,inner,cols} = actual;
  if (rows !== expected.rows || cols !== expected.cols) return false;
  // A[i,k]=(i+1)(k+1), B[k,j]=(k+1)(j+1). The expected product has
  // a closed form that changes for every distinct shared dimension.
  const operand = (height,width) => Array.from({length:height},(_,i) =>
    Array.from({length:width},(_,j) => (i+1)*(j+1)));
  const a = operand(rows,inner), b = operand(inner,cols);
  const n = expected.inner;
  const sumSquares = n*(n+1)*(2*n+1)/6;
  return a.every((row,i) => b[0].every((_,j) =>
    row.reduce((sum,x,k) => sum + x*b[k][j],0) === (i+1)*(j+1)*sumSquares));
}

function retryShape(value) {
  return fields(value,['retries','delay_ms']) && integer(value.retries,0,32)
    && integer(value.delay_ms,0,60000);
}

function retry(actual, expected) {
  if (!retryShape(actual) || !retryShape(expected)) return false;
  // A persistently failing consumer exhausts the policy, exposing extra tries.
  // The first delivery occurs at zero and never consumes a retry.
  const attempts = [0];
  let now = 0;
  for (let i=0;i<actual.retries;i++) {
    now += actual.delay_ms;
    attempts.push(now);
  }
  return attempts.length === 1 + expected.retries && actual.delay_ms === expected.delay_ms
    && attempts.every((time,i) => time === i*expected.delay_ms);
}

export function workflowShape(value,maxSteps = 4) {
  if (!fields(value,['steps'])) return false;
  const {steps} = value;
  return !isProxy(steps) && Array.isArray(steps) && integer(steps.length,3,maxSteps)
    && fields(steps,Array.from({length:steps.length},(_,i) => i),true);
}

function workflow(actual, expected) {
  if (!workflowShape(actual) || !workflowShape(expected)
      || actual.steps.length !== expected.steps.length) return false;
  let state = 'open';
  for (const [i,step] of actual.steps.entries()) {
    if (step !== expected.steps[i]) return false;
    if (step === 'reproduce' && state === 'open') state = 'reproduced';
    else if (step === 'test' && state === 'reproduced') state = 'failing-test';
    else if (step === 'fix' && (state === 'reproduced' || state === 'failing-test')) state = 'fixed';
    else if (step === 'test' && state === 'fixed') state = 'verified';
    else return false;
  }
  return state === 'verified';
}

export function verify(type,actual,expected) {
  switch (type) {
    case 'matrix': return multiply(actual,expected);
    case 'retry': return retry(actual,expected);
    case 'workflow': return workflow(actual,expected);
    default: return false;
  }
}
