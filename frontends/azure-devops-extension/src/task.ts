// The task: inputs and the pull request from the agent's variables, the comment from the binary,
// then the post.
//
// Plan: docs/plans/pending/0004-wave-4-reach.md, Step 8. Decision:
// docs/adr/0084-the-pull-request-comment-is-rendered-by-the-binary.md. Requirement: docs/prd.md#fr-reach-02.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { commentBody, parseInputs, type Run } from '../../github-pr-app/src/inputs.js';
import { ApiError, post } from './azure.js';

function required(env: NodeJS.ProcessEnv, name: string, why: string): string {
  const value = env[name];
  if (!value) throw new Error(`${name} is not set; ${why}`);
  return value;
}

/** A logging command's text, escaped as the agent reads it. */
export function escape(text: string): string {
  return text.replaceAll('%', '%AZP25').replaceAll('\r', '%0D').replaceAll('\n', '%0A');
}

/**
 * The tip of the target branch, fetched. A checkout keeps no credentials by default, so the token
 * goes to git through its environment, where no process listing shows it.
 */
function targetCommit(exec: Run, branch: string, token: string): string {
  exec('git', ['fetch', '--no-tags', '--depth=1', 'origin', branch], {
    GIT_CONFIG_COUNT: '1',
    GIT_CONFIG_KEY_0: 'http.extraheader',
    GIT_CONFIG_VALUE_0: `AUTHORIZATION: bearer ${token}`,
  });
  return exec('git', ['rev-parse', 'FETCH_HEAD']).trim();
}

/** Runs the task; returns the lines it logs. */
export async function task(env: NodeJS.ProcessEnv, exec: Run): Promise<string> {
  const inputs = parseInputs((name) => (env[`INPUT_${name.toUpperCase()}`] ?? '').trim());
  const provider = env.BUILD_REPOSITORY_PROVIDER;
  if (provider !== 'TfsGit') {
    throw new Error(
      `the repository provider is ${provider ?? 'unknown'}; this task comments on Azure Repos pull requests only`,
    );
  }
  const why = 'run this task in a pull-request build (a branch policy or `pr` validation)';
  const id = required(env, 'SYSTEM_PULLREQUEST_PULLREQUESTID', why);
  const branch = required(env, 'SYSTEM_PULLREQUEST_TARGETBRANCH', why);
  const agent = 'this runs as an Azure Pipelines task';
  const token =
    env.SYSTEM_ACCESSTOKEN ??
    required(env, 'ENDPOINT_AUTH_PARAMETER_SYSTEMVSSCONNECTION_ACCESSTOKEN', agent);
  const pull = {
    collection: required(env, 'SYSTEM_COLLECTIONURI', agent),
    project: required(env, 'SYSTEM_TEAMPROJECT', agent),
    repository: required(env, 'BUILD_REPOSITORY_ID', agent),
    id,
    token,
  };
  const body = commentBody(exec, inputs.base || targetCommit(exec, branch, token), inputs);
  const summary = join(required(env, 'AGENT_TEMPDIRECTORY', agent), 'rulebearing.md');
  writeFileSync(summary, body);
  const upload = `##vso[task.uploadsummary]${summary}`;
  try {
    const done = await post(pull, body, inputs.comment);
    return `${upload}\nrulebearing: comment ${done} on pull request ${id}`;
  } catch (error) {
    // The comment is a report, never the gate.
    if (error instanceof ApiError && error.status === 403) {
      return `${upload}\n##vso[task.logissue type=warning]${escape(`rulebearing could not comment, so the report is in the build summary. The build service needs "Contribute to pull requests" on the repository. ${error.message}`)}`;
    }
    throw error;
  }
}
