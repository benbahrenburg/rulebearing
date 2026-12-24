// The GitHub action against a server that keeps comments as GitHub does, with the real binary.
// Plan: docs/plans/pending/0004-wave-4-reach.md, Step 7. Requirement: docs/prd.md#fr-reach-02.
import { execFile } from 'node:child_process';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { action, escape } from '../src/action.js';
import { commentBody, ensureCommit, MARKER, parseInputs, run, type Run } from '../src/inputs.js';
import { pathWithBinary, repository, serve, type Repository, type Server } from './fixture.js';

interface Stored {
  id: number;
  body: string;
  user: { login: string; type: string } | null;
}

const BOT = { login: 'github-actions[bot]', type: 'Bot' };
let repo: Repository;
let server: Server;
let comments: Stored[];
let refuse: number | undefined;
let login: string | undefined;
let env: NodeJS.ProcessEnv;
let exec: Run;

beforeAll(() => {
  repo = repository();
  const path = pathWithBinary();
  const cwd = repo.dir;
  exec = (program, args, extra) => {
    const before = process.cwd();
    process.chdir(cwd);
    try {
      return run(program, args, { PATH: path, ...extra });
    } finally {
      process.chdir(before);
    }
  };
});
afterAll(() => {
  rmSync(repo.dir, { recursive: true, force: true });
});

beforeEach(async () => {
  comments = [];
  refuse = undefined;
  login = undefined;
  server = await serve(({ method, path, body }) => {
    if (refuse !== undefined && method !== 'GET')
      return { status: refuse, json: { message: 'no' } };
    if (path === '/user') {
      return login === undefined
        ? { status: 403, json: { message: 'Resource not accessible by integration' } }
        : { json: { login } };
    }
    const text = (body as { body: string } | undefined)?.body ?? '';
    if (method === 'POST') {
      const user = login === undefined ? BOT : { login, type: 'User' };
      comments.push({ id: comments.length + 1, body: text, user });
      return { status: 201, json: comments.at(-1) };
    }
    if (method === 'PATCH') {
      const found = comments.find((c) => path.endsWith(`/issues/comments/${String(c.id)}`));
      if (!found) return { status: 404, json: {} };
      found.body = text;
      return { json: found };
    }
    const page = Number(new URL(path, 'http://x').searchParams.get('page'));
    return { json: comments.slice((page - 1) * 100, page * 100) };
  });
  const event = join(repo.dir, '.git', 'event.json');
  writeFileSync(event, JSON.stringify({ pull_request: { number: 7, base: { sha: repo.base } } }));
  const summary = join(repo.dir, '.git', 'summary.md');
  writeFileSync(summary, '');
  env = {
    GITHUB_API_URL: server.url,
    GITHUB_EVENT_PATH: event,
    GITHUB_REPOSITORY: 'o/r',
    GITHUB_STEP_SUMMARY: summary,
    'INPUT_GITHUB-TOKEN': 'secret',
  };
});
afterEach(async () => {
  await server.close();
});

describe('the action', () => {
  it('runs twice and leaves one comment, updated in place', async () => {
    expect(await action(env, exec)).toBe('rulebearing: comment created on pull request 7');
    const [first] = comments;
    expect(first?.body.startsWith(MARKER)).toBe(true);
    expect(first?.body).toContain('1 new violation');
    expect(first?.body).toContain('Call the store through src/services');
    const body = first?.body;
    if (first) first.body = `${MARKER}\nan older report`;
    expect(await action(env, exec)).toBe('rulebearing: comment updated on pull request 7');
    expect(comments).toHaveLength(1);
    expect(comments[0]?.body).toBe(body);
    expect(server.calls.every((c) => c.authorization === 'Bearer secret')).toBe(true);
    expect(readFileSync(env.GITHUB_STEP_SUMMARY ?? '', 'utf8')).toBe(`${body ?? ''}${body ?? ''}`);
  });

  it('adds a comment per run with always-new', async () => {
    env.INPUT_COMMENT = 'always-new';
    await action(env, exec);
    await action(env, exec);
    expect(comments).toHaveLength(2);
  });

  it('finds its comment past the first page and leaves a person’s marked comment alone', async () => {
    const person = { login: 'someone', type: 'User' };
    comments = Array.from({ length: 120 }, (_, i) => ({ id: i + 1, body: 'hello', user: person }));
    comments[3] = { id: 4, body: `${MARKER} mine now`, user: person };
    comments[110] = { id: 111, body: `${MARKER} old`, user: BOT };
    expect(await action(env, exec)).toContain('updated');
    expect(comments).toHaveLength(120);
    expect(comments[3].body).toBe(`${MARKER} mine now`);
    expect(comments[110].body).toContain('1 new violation');
    // Without a comment of its own it adds one: the person's is still not touched.
    comments[110] = { id: 111, body: 'hello', user: null };
    expect(await action(env, exec)).toContain('created');
    expect(comments[3].body).toBe(`${MARKER} mine now`);
  });

  it('updates its own comment when the token is a person’s', async () => {
    login = 'someone';
    await action(env, exec);
    expect(await action(env, exec)).toContain('updated');
    expect(comments).toHaveLength(1);
  });

  it('warns, with the report in the summary, when the token may not comment', async () => {
    refuse = 403;
    const line = await action(env, exec);
    expect(line).toMatch(/^::warning::.*pull-requests: write/u);
    expect(readFileSync(env.GITHUB_STEP_SUMMARY ?? '', 'utf8')).toContain(MARKER);
  });

  it('fails on any other answer', async () => {
    refuse = 500;
    await expect(action(env, exec)).rejects.toThrow(/GitHub answered 500 to POST/u);
  });

  it('runs as the runner starts it, from the committed dist/', async () => {
    const main = fileURLToPath(new URL('../dist/main.js', import.meta.url));
    const start = (extra: NodeJS.ProcessEnv): Promise<{ stdout: string }> =>
      promisify(execFile)(process.execPath, [main], {
        cwd: repo.dir,
        env: { ...env, PATH: pathWithBinary(), ...extra },
      });
    expect((await start({})).stdout).toBe('rulebearing: comment created on pull request 7\n');
    expect((await start({})).stdout).toBe('rulebearing: comment updated on pull request 7\n');
    expect(comments).toHaveLength(1);
    await expect(start({ INPUT_BASE: 'nope' })).rejects.toMatchObject({
      code: 1,
      stdout: expect.stringMatching(
        /^::error::rulebearing pr-comment: unknown revision/u,
      ) as string,
    });
  });

  it('names what is missing', async () => {
    await expect(action({ ...env, 'INPUT_GITHUB-TOKEN': '' }, exec)).rejects.toThrow(
      /github-token/u,
    );
    await expect(action({ ...env, GITHUB_EVENT_PATH: undefined }, exec)).rejects.toThrow(
      /GITHUB_EVENT_PATH is not set/u,
    );
    await expect(action({ ...env, INPUT_BASE: 'nope' }, exec)).rejects.toThrow(
      /unknown revision `nope`/u,
    );
    writeFileSync(env.GITHUB_EVENT_PATH ?? '', '{}');
    await expect(action(env, exec)).rejects.toThrow(/no pull request/u);
  });
});

describe('the inputs', () => {
  const read =
    (values: Record<string, string>) =>
    (name: string): string =>
      values[name] ?? '';

  it('have the frozen defaults and refuse anything else', () => {
    expect(parseInputs(read({}))).toEqual({ base: '', config: '', cache: true, comment: 'update' });
    expect(parseInputs(read({ cache: 'false', comment: 'always-new' }))).toMatchObject({
      cache: false,
      comment: 'always-new',
    });
    expect(() => parseInputs(read({ cache: 'yes' }))).toThrow(/use true or false/u);
    expect(() => parseInputs(read({ comment: 'never' }))).toThrow(/use update or always-new/u);
  });

  it('become the command line', () => {
    const seen: (readonly string[])[] = [];
    const fake: Run = (_, args) => {
      seen.push(args);
      return MARKER;
    };
    commentBody(fake, 'main', { base: '', config: 'c.yaml', cache: false, comment: 'update' });
    expect(seen).toEqual([['pr-comment', '--base', 'main', '--config', 'c.yaml', '--no-cache']]);
    const inputs = { base: '', config: '', cache: true, comment: 'update' } as const;
    expect(() => commentBody(() => 'usage', 'main', inputs)).toThrow(/older than the action/u);
  });

  it('fetch a base commit only when the checkout lacks it', () => {
    const seen: string[] = [];
    ensureCommit((_, args) => {
      seen.push(args[0] ?? '');
      return '';
    }, 'abc');
    expect(seen).toEqual(['cat-file']);
    ensureCommit((_, args) => {
      seen.push(args.join(' '));
      if (args[0] === 'cat-file') throw new Error('missing');
      return '';
    }, 'abc');
    expect(seen.at(-1)).toBe('fetch --no-tags --depth=1 origin abc');
  });

  it('report a program that is not installed, and a workflow command on one line', () => {
    expect(() => run('rulebearing-is-not-here', [])).toThrow(/not on the PATH/u);
    expect(escape('50%\r\nx')).toBe('50%25%0D%0Ax');
  });
});

it('the marker is the binary’s', () => {
  const source = readFileSync(
    new URL('../../../crates/rb-report/src/pr_comment.rs', import.meta.url),
    'utf8',
  );
  expect(source).toContain(`pub const MARKER: &str = "${MARKER}";`);
});
