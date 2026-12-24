// A two-commit repository that adds one violation, and an HTTP server that records what it is asked:
// what both front-ends' tests run against. No request leaves the machine.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs';
import { createServer, type IncomingMessage } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

/** The PATH with this repository's binary first; `cargo build -p rb-cli` writes it. */
export function pathWithBinary(): string {
  const binary =
    process.env.RULEBEARING_BINARY ??
    fileURLToPath(new URL('../../../target/debug/rulebearing', import.meta.url));
  if (!existsSync(binary)) throw new Error(`${binary} is missing; run cargo build -p rb-cli`);
  return `${dirname(binary)}${delimiter}${process.env.PATH ?? ''}`;
}

const RULES = `rules:
  dependencies:
    forbidden:
      - name: routes-not-to-db
        comment: "adr:0001"
        fix: Call the store through src/services
        severity: error
        from: { path: "^src/routes/" }
        to: { path: "^src/db/" }
`;

export interface Repository {
  readonly dir: string;
  readonly base: string;
}

export function git(dir: string, ...args: string[]): string {
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_')),
  );
  const identity = ['-c', 'user.name=t', '-c', 'user.email=t@example.invalid'];
  const quiet = ['-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null'];
  return execFileSync('git', [...identity, ...quiet, ...args], {
    cwd: dir,
    encoding: 'utf8',
    env,
  }).trim();
}

export function repository(): Repository {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'rb-pr-comment-')));
  const write = (file: string, text: string): void => {
    mkdirSync(dirname(join(dir, file)), { recursive: true });
    writeFileSync(join(dir, file), text);
  };
  write('.gitignore', '.graph/\n');
  write('rulebearing.yaml', RULES);
  write('src/db/store.ts', 'export const store = 1;\n');
  write('src/routes/a.ts', 'export const a = 1;\n');
  git(dir, 'init', '--quiet', '--initial-branch=main');
  git(dir, 'add', '.');
  git(dir, 'commit', '--quiet', '-m', 'base');
  const base = git(dir, 'rev-parse', 'HEAD');
  git(dir, 'remote', 'add', 'origin', dir);
  git(dir, 'checkout', '--quiet', '-b', 'change');
  write('src/routes/a.ts', "import { store } from '../db/store';\nexport const a = store;\n");
  git(dir, 'commit', '--quiet', '-am', 'a route reads the store');
  return { dir, base };
}

export interface Call {
  readonly method: string;
  readonly path: string;
  readonly authorization: string | undefined;
  readonly body: unknown;
}

export type Answer = (call: Call) => { status?: number; json: unknown };

export interface Server {
  readonly url: string;
  readonly calls: Call[];
  readonly close: () => Promise<void>;
}

async function read(message: IncomingMessage): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const chunk of message) chunks.push(chunk as Buffer);
  return Buffer.concat(chunks).toString('utf8');
}

/** Starts a server that answers with `answer` and keeps every call. */
export async function serve(answer: Answer): Promise<Server> {
  const calls: Call[] = [];
  const server = createServer((request, response) => {
    void read(request).then((text) => {
      const call: Call = {
        method: request.method ?? '',
        path: request.url ?? '',
        authorization: request.headers.authorization,
        body: text === '' ? undefined : JSON.parse(text),
      };
      calls.push(call);
      const { status = 200, json } = answer(call);
      response.writeHead(status, { 'content-type': 'application/json' });
      response.end(JSON.stringify(json));
    });
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  return {
    url: `http://127.0.0.1:${String((server.address() as AddressInfo).port)}`,
    calls,
    close: () =>
      new Promise((resolve) => {
        server.close(() => {
          resolve();
        });
      }),
  };
}
