// The Azure Pipelines task against a server that keeps threads as Azure DevOps does, with the real
// binary. Plan: docs/plans/pending/0004-wave-4-reach.md, Step 8. Requirement: docs/prd.md#fr-reach-02.
import { readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { MARKER, run, type Run } from '../../github-pr-app/src/inputs.js';
import {
  pathWithBinary,
  repository,
  serve,
  type Repository,
  type Server,
} from '../../github-pr-app/test/fixture.js';
import { escape, task } from '../src/task.js';

interface Thread {
  id: number;
  status: string;
  isDeleted?: boolean;
  comments: { id: number; content: string; author: { id: string }; isDeleted?: boolean }[];
}

const THREADS = '/org/My%20Project/_apis/git/repositories/repo-id/pullRequests/7/threads';
let repo: Repository;
let server: Server;
let threads: Thread[];
let refuse: number | undefined;
let env: NodeJS.ProcessEnv;
let exec: Run;
let environments: (Readonly<Record<string, string>> | undefined)[];

beforeAll(() => {
  repo = repository();
  const path = pathWithBinary();
  exec = (program, args, extra) => {
    environments.push(extra);
    const before = process.cwd();
    process.chdir(repo.dir);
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
  threads = [];
  environments = [];
  refuse = undefined;
  server = await serve(({ method, path, body }) => {
    if (refuse !== undefined && method !== 'GET') return { status: refuse, json: {} };
    const { pathname } = new URL(path, 'http://x');
    if (pathname === '/org/_apis/connectionData') {
      return { json: { authenticatedUser: { id: 'build' } } };
    }
    if (method === 'POST' && pathname === THREADS) {
      const sent = body as { status: string; comments: { content: string }[] };
      threads.push({
        id: threads.length + 10,
        status: sent.status,
        comments: sent.comments.map((c, i) => ({ ...c, id: i + 1, author: { id: 'build' } })),
      });
      return { json: threads.at(-1) };
    }
    if (method === 'PATCH') {
      const match = /\/threads\/(\d+)\/comments\/(\d+)$/u.exec(pathname);
      const found = threads
        .find((t) => t.id === Number(match?.[1]))
        ?.comments.find((c) => c.id === Number(match?.[2]));
      if (!found) return { status: 404, json: {} };
      found.content = (body as { content: string }).content;
      return { json: found };
    }
    return pathname === THREADS ? { json: { value: threads } } : { status: 404, json: {} };
  });
  env = {
    AGENT_TEMPDIRECTORY: join(repo.dir, '.git'),
    BUILD_REPOSITORY_ID: 'repo-id',
    BUILD_REPOSITORY_PROVIDER: 'TfsGit',
    ENDPOINT_AUTH_PARAMETER_SYSTEMVSSCONNECTION_ACCESSTOKEN: 'secret',
    SYSTEM_COLLECTIONURI: `${server.url}/org/`,
    SYSTEM_PULLREQUEST_PULLREQUESTID: '7',
    SYSTEM_PULLREQUEST_TARGETBRANCH: 'refs/heads/main',
    SYSTEM_TEAMPROJECT: 'My Project',
  };
});
afterEach(async () => {
  await server.close();
});

describe('the task', () => {
  it('runs twice and leaves one closed thread, updated in place', async () => {
    const summary = join(repo.dir, '.git', 'rulebearing.md');
    expect(await task(env, exec)).toBe(
      `##vso[task.uploadsummary]${summary}\nrulebearing: comment created on pull request 7`,
    );
    const first = threads[0]?.comments[0];
    const body = first?.content;
    expect(body?.startsWith(MARKER)).toBe(true);
    expect(body).toContain('1 new violation');
    expect(body).toContain(repo.base);
    expect(threads[0]?.status).toBe('closed');
    expect(readFileSync(summary, 'utf8')).toBe(body);
    if (first) first.content = `${MARKER}\nan older report`;
    expect(await task(env, exec)).toContain('comment updated');
    expect(threads).toHaveLength(1);
    expect(threads[0]?.comments[0]?.content).toBe(body);
    expect(server.calls.every((c) => c.authorization === 'Bearer secret')).toBe(true);
    expect(environments[0]?.GIT_CONFIG_VALUE_0).toBe('AUTHORIZATION: bearer secret');
  });

  it('adds a thread per run with always-new, against the base it is given', async () => {
    const again = { ...env, INPUT_COMMENT: 'always-new', INPUT_BASE: repo.base };
    await task(again, exec);
    await task(again, exec);
    expect(threads).toHaveLength(2);
    expect(environments.every((e) => e === undefined)).toBe(true);
  });

  it('leaves another author’s marked comment and a deleted one alone', async () => {
    const content = `${MARKER} mine`;
    threads = [
      { id: 1, status: 'active', comments: [{ id: 1, content, author: { id: 'someone' } }] },
      {
        id: 2,
        status: 'closed',
        comments: [{ id: 1, content, author: { id: 'build' }, isDeleted: true }],
      },
      {
        id: 3,
        status: 'closed',
        isDeleted: true,
        comments: [{ id: 1, content, author: { id: 'build' } }],
      },
    ];
    expect(await task(env, exec)).toContain('comment created');
    expect(threads.slice(0, 3).every((t) => t.comments[0]?.content === content)).toBe(true);
  });

  it('warns when the build service may not comment, and fails on any other answer', async () => {
    refuse = 403;
    expect(await task(env, exec)).toMatch(/type=warning\].*Contribute to pull requests/u);
    refuse = 500;
    await expect(task(env, exec)).rejects.toThrow(/Azure DevOps answered 500 to POST/u);
  });

  it('names what is missing', async () => {
    await expect(task({ ...env, BUILD_REPOSITORY_PROVIDER: 'GitHub' }, exec)).rejects.toThrow(
      /Azure Repos pull requests only/u,
    );
    await expect(
      task({ ...env, SYSTEM_PULLREQUEST_PULLREQUESTID: undefined }, exec),
    ).rejects.toThrow(/pull-request build/u);
  });

  it('escapes a logging command', () => {
    expect(escape('50%\r\nx')).toBe('50%AZP25%0D%0Ax');
  });
});
