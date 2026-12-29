// Run in a project with the packed `rulebearing-wasm` installed (smoke.sh): imports it by name
// through both entries, Node's and the one a browser gets, and holds each to the command line's
// committed output over the playground's fixtures. The module's own suite is
// crates/rb-wasm/tests/wasm.mjs; this proves the package.
// Usage: node smoke.mjs <crates/rb-wasm/tests/fixtures>
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const fixtures = path.resolve(process.argv[2] ?? '');
const installed = createRequire(path.join(process.cwd(), 'smoke.mjs'));
const manifestPath = installed.resolve('rulebearing-wasm/package.json');
const { version } = JSON.parse(readFileSync(manifestPath, 'utf8'));

const node = await import('rulebearing-wasm');
await node.default();

const browser = await import(
    pathToFileURL(path.join(path.dirname(manifestPath), 'rb_wasm.js')).href + '?browser'
);
await browser.default({
    module_or_path: readFileSync(installed.resolve('rulebearing-wasm/rb_wasm_bg.wasm')),
});

let compared = 0;
for (const [entry, rb] of [
    ['node', node],
    ['browser', browser],
]) {
    assert.equal(rb.version(), version, `${entry}: version`);
    for (const [name, cruise, rule] of [
        ['typescript', rb.cruise_ts, 'no-circular'],
        ['python', rb.cruise_py, 'ui-not-to-models'],
    ]) {
        const repo = path.join(fixtures, name, 'repo');
        const files = new Map(
            readdirSync(repo, { recursive: true, withFileTypes: true })
                .filter((each) => each.isFile())
                .map((each) => path.join(each.parentPath, each.name))
                .map((full) => [
                    path.relative(repo, full).split(path.sep).join('/'),
                    readFileSync(full, 'utf8'),
                ]),
        );
        const config = files.get('rulebearing.yaml');
        const expected = (file) =>
            readFileSync(path.join(fixtures, name, 'expected', file), 'utf8');
        for (const type of ['err-long', 'json']) {
            const printed = cruise(files, config, type);
            if (type === 'json') {
                // The committed document carries a fixed clock; the findings are what is compared.
                assert.deepEqual(
                    JSON.parse(printed).summary.violations,
                    JSON.parse(expected('json.out')).summary.violations,
                    `${entry}: ${name} ${type}`,
                );
            } else {
                assert.equal(printed, expected(`${type}.out`), `${entry}: ${name} ${type}`);
            }
            compared += 1;
        }
        const graph = expected('json.out');
        assert.equal(
            rb.explain(config, graph, rule),
            expected(`explain-${rule}.out`),
            `${entry}: ${name} explain`,
        );
        assert.equal(
            JSON.parse(rb.evaluate(config, graph, 'json')).summary.violations.length,
            JSON.parse(graph).summary.violations.length,
            `${entry}: ${name} evaluate`,
        );
        compared += 2;
    }
}
process.stdout.write(`rulebearing-wasm ${version}: ${String(compared)} outputs equal the CLI's\n`);
