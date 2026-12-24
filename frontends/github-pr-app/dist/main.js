// The action's entry point (action.yml): runs it and turns a failure into the step's error.
// Plan: docs/plans/pending/0004-wave-4-reach.md, Step 7.
import { action, escape } from './action.js';
import { run } from './inputs.js';
try {
    process.stdout.write(`${await action(process.env, run)}\n`);
}
catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    process.stdout.write(`::error::${escape(message)}\n`);
    process.exitCode = 1;
}
