# rulebearing-wasm

Rulebearing's rule engine as a WebAssembly module: check architecture rules in a browser, an editor extension or a Node script, with no binary to install. It is the module behind the [playground](https://benbahrenburg.github.io/rulebearing/playground.html). Source, documentation and releases: https://github.com/benbahrenburg/rulebearing

```sh
npm install rulebearing-wasm
```

```javascript
import init, { cruise_ts } from 'rulebearing-wasm';

await init(); // loads the module in a browser; already loaded in Node

const files = new Map([
  ['src/web/page.ts', "import { db } from '../data/db';\nexport const page = db;\n"],
  ['src/data/db.ts', 'export const db = 1;\n'],
]);
const config = `
forbidden:
  - name: web-not-to-data
    severity: error
    fix: Call the service layer instead.
    from: { path: ^src/web/ }
    to: { path: ^src/data/ }
`;
console.log(cruise_ts(files, config, 'err-long'));
```

Every function takes and returns strings, and throws a string that says what is wrong.

| Export | Does |
| --- | --- |
| `init()` (default) | loads the module; a browser must await it before any other call |
| `cruise_ts(files, config, outputType)` | extracts TypeScript and JavaScript from a `Map` or an object of paths to source text, evaluates the rules, and renders the report |
| `cruise_py(files, config, outputType)` | the same for Python |
| `evaluate(config, cruiseJson, outputType)` | evaluates the rules over a cruise result another run saved with `--output-type json`, from any language |
| `explain(config, cruiseJson, rule)` | what `rulebearing explain <rule>` prints |
| `version()` | the version, which is the package's |

`outputType` is a [reporter](../../docs/reporters.md) name such as `err-long`, `json`, `agent`, `sarif` or `mermaid`. The output is the command line's for the same input.

## What it does not take

- **JavaScript configurations.** The sandbox that runs them is not in this build; write the configuration as YAML or JSON ([ADR-0067](../../docs/adr/0067-the-playground-facade-and-an-optional-javascript-engine.md)).
- **Anything on disk.** A configuration that extends or reads a second file is refused, naming the file.
- **.NET assemblies and Java class files.** Cruise them with the [`rulebearing`](../npm/README.md) command line and pass its JSON to `evaluate`.

To gate a build, use the `rulebearing` package: it reads the repository itself, caches, and exits with a code. This package never sends anything anywhere.

## How it is built

[`pack.sh`](pack.sh) compiles [`crates/rb-wasm`](../../crates/rb-wasm/src/lib.rs) for `wasm32-unknown-unknown` and binds it with `wasm-bindgen --target web`. [`node.js`](node.js) loads the same file in Node. [`smoke.sh`](smoke.sh) installs the packed tarball and compares its output with the command line's. [release.yml](../../.github/workflows/release.yml) publishes it at the binary's version ([ADR-0089](../../docs/adr/0089-the-wasm-module-is-published-as-rulebearing-wasm.md), [docs/release.md](../../docs/release.md#the-wasm-package-from-wave-4)).
