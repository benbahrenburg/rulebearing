// The task's entry point (task/task.json): runs it and turns a failure into the task's result.
// Plan: docs/plans/pending/0004-wave-4-reach.md, Step 8.
import { run } from '../../github-pr-app/src/inputs.js';
import { escape, task } from './task.js';

try {
  process.stdout.write(`${await task(process.env, run)}\n`);
} catch (error) {
  const message = error instanceof Error ? error.message : String(error);
  process.stdout.write(`##vso[task.complete result=Failed;]${escape(message)}\n`);
  process.exitCode = 1;
}
