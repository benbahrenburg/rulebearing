# ADR-0089: The wasm module is published to npm as `rulebearing-wasm`

- **Status:** Accepted (2026-12-29, by the owner: "accept the proposed ADRs"; proposed 2026-12-29)
- **Date:** 2026-12-29
- **Derives from:** [plan 0004 § 1.12](../plans/pending/0004-wave-4-reach.md#112-operational-impact) ("`rb-wasm` published to npm as `@rulebearing/wasm` if the organisation is verified, otherwise `rulebearing-wasm`"); [ADR-0085](0085-packages-before-ci-platform-integrations.md) (libraries that others use come first); [ADR-0067](0067-the-playground-facade-and-an-optional-javascript-engine.md) (the facade); [ADR-0020](0020-single-name-across-registries.md) (unscoped names); [ADR-0069](0069-npm-publishes-by-trusted-publishing.md)
- **Constrains:** `wrappers/wasm/`, the exports of `crates/rb-wasm`, `.github/workflows/release.yml` (`npm-pack`, `npm-install-check`, `npm-publish`), [docs/release.md](../release.md)
- **Requirements:** [FR-REACH-01](../prd.md#fr-reach-01), [FR-DIST-01](../prd.md#fr-dist-01)

## Context

`crates/rb-wasm` runs the rule engine and the TypeScript and Python extractors on strings, with no disk and no process. Today only the playground can use it. The plan calls for publishing it, and the `@rulebearing` npm scope is not held.

`wasm-bindgen` writes a different JavaScript file for each target. Its `web` output is an ES module that loads the wasm file with `fetch`, which Node cannot do for a `file:` URL. Its `nodejs` output is CommonJS and does not run in a browser.

## Decision

**One package, `rulebearing-wasm`, with one wasm file and two entries.**

- The `web` output is the package. Browsers and bundlers get it as is.
- Node gets `node.js` through the `node` export condition. It reads the same wasm file from disk and initialises the module at import. Its default export resolves at once, so `await init()` is correct in both.
- The exports are the five of [plan 0004 § 1.6](../plans/pending/0004-wave-4-reach.md#16-interfaces-and-contracts-this-wave-freezes) and `wasm-bindgen`'s initialisers. The plan froze those five signatures; publishing makes them a public contract.
- The version is the binary's, and `pack.sh` refuses any other, because `version()` prints the workspace's.
- `release.yml` packs it with the other npm packages, install-checks it on the three operating systems, and publishes it last. As with the rule library ([ADR-0071](0071-the-rule-library-ships-from-this-repository.md)), npm cannot trust a package that does not exist, so the first publish is the maintainer's.

## Consequences

- An editor extension, a web page or a Node script can check rules with one dependency and no platform binary.
- A change to an `rb-wasm` signature is now a breaking change for its users, not only for the playground.
- The next release has two npm packages that need a first publish from the maintainer's session. The publish job attempts both and names each one that fails.
- The package takes no JavaScript configuration ([ADR-0067](0067-the-playground-facade-and-an-optional-javascript-engine.md)), no .NET assembly and no Java class file. Its README says so.

## Alternatives considered

| Option | Why not |
| --- | --- |
| Ship both `wasm-bindgen` outputs | Two copies of a wasm file of about 10 MB, for a difference of a few lines of loading code |
| Export it from the `rulebearing` package | Every install of the command line would carry the module, and a browser project would install the platform binaries |
| Publish the crate's `nodejs` output only | It does not run in a browser, which is what the module is for |
