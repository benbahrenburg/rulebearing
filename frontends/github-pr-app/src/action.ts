// The action: inputs and the event from the environment, the comment from the binary, then the post.
//
// Plan: docs/plans/pending/0004-wave-4-reach.md, Step 7. Decision:
// docs/adr/0084-the-pull-request-comment-is-rendered-by-the-binary.md. Requirement: docs/prd.md#fr-reach-02.
import { appendFileSync, readFileSync } from 'node:fs';
import { ApiError, post } from './github.js';
import { commentBody, ensureCommit, parseInputs, type Run } from './inputs.js';

interface Event {
  readonly pull_request?: { readonly number: number; readonly base: { readonly sha: string } };
}

function required(env: NodeJS.ProcessEnv, name: string): string {
  const value = env[name];
  if (!value) throw new Error(`${name} is not set; this runs as a GitHub action`);
  return value;
}

/** A workflow command's text, escaped as the runner reads it. */
export function escape(text: string): string {
  return text.replaceAll('%', '%25').replaceAll('\r', '%0D').replaceAll('\n', '%0A');
}

/** Runs the action; returns the line it logs. */
export async function action(env: NodeJS.ProcessEnv, exec: Run): Promise<string> {
  const input = (name: string): string => (env[`INPUT_${name.toUpperCase()}`] ?? '').trim();
  const inputs = parseInputs(input);
  const event = JSON.parse(readFileSync(required(env, 'GITHUB_EVENT_PATH'), 'utf8')) as Event;
  const pull = event.pull_request;
  if (!pull) {
    throw new Error('the event has no pull request; run this action on pull_request');
  }
  const token = input('github-token');
  if (!token) throw new Error('the input github-token is empty');
  if (!inputs.base) ensureCommit(exec, pull.base.sha);
  const body = commentBody(exec, inputs.base || pull.base.sha, inputs);
  if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, body);
  try {
    const done = await post(
      {
        api: env.GITHUB_API_URL ?? 'https://api.github.com',
        token,
        repository: required(env, 'GITHUB_REPOSITORY'),
        number: pull.number,
      },
      body,
      inputs.comment,
    );
    return `rulebearing: comment ${done} on pull request ${String(pull.number)}`;
  } catch (error) {
    // A fork's pull request has a read-only token. The comment is a report, never the gate.
    if (error instanceof ApiError && error.status === 403) {
      return `::warning::${escape(`rulebearing could not comment, so the report is in the job summary. The token needs pull-requests: write, which a pull request from a fork does not get. ${error.message}`)}`;
    }
    throw error;
  }
}
