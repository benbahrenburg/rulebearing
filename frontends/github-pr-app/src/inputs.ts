// The four inputs the GitHub action and the Azure DevOps task share, and the call to the binary.
//
// Plan: docs/plans/pending/0004-wave-4-reach.md § 1.6 (the inputs) and Step 7. Decision:
// docs/adr/0084-the-pull-request-comment-is-rendered-by-the-binary.md.
import { execFileSync } from 'node:child_process';

/** The first line of every comment, `MARKER` of crates/rb-report/src/pr_comment.rs. */
export const MARKER = '<!-- rulebearing:pr-comment v1 -->';

export interface Inputs {
  /** The revision to compare with; empty for the pull request's own base. */
  readonly base: string;
  /** The configuration file; empty for the one the binary finds. */
  readonly config: string;
  readonly cache: boolean;
  readonly comment: 'update' | 'always-new';
}

/** Checks the inputs as the platform hands them over, all strings. */
export function parseInputs(read: (name: string) => string): Inputs {
  const cache = read('cache') || 'true';
  if (cache !== 'true' && cache !== 'false') {
    throw new Error(`the input cache is \`${cache}\`; use true or false`);
  }
  const comment = read('comment') || 'update';
  if (comment !== 'update' && comment !== 'always-new') {
    throw new Error(`the input comment is \`${comment}\`; use update or always-new`);
  }
  return { base: read('base'), config: read('config'), cache: cache === 'true', comment };
}

/** Runs a program, with `env` added to the process's, and returns its standard output. */
export type Run = (
  program: string,
  args: readonly string[],
  env?: Readonly<Record<string, string>>,
) => string;

/** {@link Run} for real; a failure's error is the program's own message. */
export const run: Run = (program, args, env = {}) => {
  try {
    return execFileSync(program, args, {
      encoding: 'utf8',
      env: { ...process.env, ...env },
      maxBuffer: 64 * 1024 * 1024,
      stdio: ['ignore', 'pipe', 'pipe'],
    });
  } catch (error) {
    const failed = error as NodeJS.ErrnoException & { stderr?: string };
    if (failed.code === 'ENOENT') {
      throw new Error(`${program} is not on the PATH; install it in an earlier step`, {
        cause: error,
      });
    }
    const message = failed.stderr?.trim() ?? '';
    throw new Error(message === '' ? failed.message : message, { cause: error });
  }
};

/** Makes sure `sha` is in the checkout, fetching that commit alone when it is not. */
export function ensureCommit(exec: Run, sha: string): void {
  try {
    exec('git', ['cat-file', '-e', `${sha}^{commit}`]);
  } catch {
    exec('git', ['fetch', '--no-tags', '--depth=1', 'origin', sha]);
  }
}

/** The comment, as `rulebearing pr-comment` prints it. */
export function commentBody(exec: Run, base: string, inputs: Inputs): string {
  const args = ['pr-comment', '--base', base];
  if (inputs.config) args.push('--config', inputs.config);
  if (!inputs.cache) args.push('--no-cache');
  const body = exec('rulebearing', args);
  if (!body.startsWith(MARKER)) {
    throw new Error(
      'rulebearing pr-comment printed no comment; is the binary older than the action?',
    );
  }
  return body;
}
