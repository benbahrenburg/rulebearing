// The Node entry of `rulebearing-wasm`: the same module a browser loads, compiled from the file
// beside this one when it is imported, because Node's `fetch` does not read `file:` URLs. The
// default export keeps the browser's shape, so `await init()` is correct in both and does nothing
// more here.
//
// Decision: docs/adr/0089-the-wasm-module-is-published-as-rulebearing-wasm.md.
// Plan: docs/plans/pending/0004-wave-4-reach.md, § 1.12. Requirement: docs/prd.md#fr-reach-01.
import { readFileSync } from 'node:fs';
import { initSync } from './rb_wasm.js';

const loaded = initSync({
  module: readFileSync(new URL('./rb_wasm_bg.wasm', import.meta.url)),
});

export * from './rb_wasm.js';

/** Resolves to the module's exports, already loaded. */
export default function init() {
  return Promise.resolve(loaded);
}
