// The pull request's comments over GitHub's REST API: find the earlier one, then edit or add.
//
// Plan: docs/plans/pending/0004-wave-4-reach.md, Step 7. Decision:
// docs/adr/0084-the-pull-request-comment-is-rendered-by-the-binary.md.
import { MARKER } from './inputs.js';

/** An answer from the API that is not a success. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

export interface PullRequest {
  /** The API's root, `GITHUB_API_URL`. */
  readonly api: string;
  readonly token: string;
  /** `owner/name`. */
  readonly repository: string;
  readonly number: number;
}

interface Comment {
  readonly id: number;
  readonly body?: string | null;
  readonly user?: { readonly login: string; readonly type: string } | null;
}

const PAGE = 100;

async function request(
  pull: PullRequest,
  method: string,
  path: string,
  body?: string,
): Promise<unknown> {
  const response = await fetch(`${pull.api}${path}`, {
    method,
    headers: {
      accept: 'application/vnd.github+json',
      authorization: `Bearer ${pull.token}`,
      'content-type': 'application/json',
      'user-agent': 'rulebearing-pr-comment',
      'x-github-api-version': '2022-11-28',
    },
    ...(body === undefined ? {} : { body: JSON.stringify({ body }) }),
  });
  const text = await response.text();
  if (!response.ok) {
    throw new ApiError(
      response.status,
      `GitHub answered ${String(response.status)} to ${method} ${path}: ${text.slice(0, 300)}`,
    );
  }
  return JSON.parse(text);
}

/** The login a personal token belongs to; undefined for a workflow's own token, which has none. */
async function ownLogin(pull: PullRequest): Promise<string | undefined> {
  try {
    return ((await request(pull, 'GET', '/user')) as { login: string }).login;
  } catch (error) {
    if (error instanceof ApiError && (error.status === 401 || error.status === 403)) {
      return undefined;
    }
    throw error;
  }
}

/**
 * The first comment that carries the marker and is ours. The marker is public text, so a comment a
 * person wrote with it is left alone unless the token is that person's.
 */
async function find(pull: PullRequest): Promise<number | undefined> {
  const marked: Comment[] = [];
  for (let page = 1; ; page += 1) {
    const comments = (await request(
      pull,
      'GET',
      `/repos/${pull.repository}/issues/${String(pull.number)}/comments?per_page=${String(PAGE)}&page=${String(page)}`,
    )) as Comment[];
    marked.push(...comments.filter((c) => c.body?.startsWith(MARKER)));
    if (comments.length < PAGE) break;
  }
  const bot = marked.find((c) => c.user?.type === 'Bot');
  if (bot !== undefined || marked.length === 0) return bot?.id;
  const login = await ownLogin(pull);
  return marked.find((c) => login !== undefined && c.user?.login === login)?.id;
}

/** Posts `body`: over the earlier comment with `update`, as a new one otherwise. */
export async function post(
  pull: PullRequest,
  body: string,
  mode: 'update' | 'always-new',
): Promise<'updated' | 'created'> {
  const earlier = mode === 'update' ? await find(pull) : undefined;
  if (earlier !== undefined) {
    await request(
      pull,
      'PATCH',
      `/repos/${pull.repository}/issues/comments/${String(earlier)}`,
      body,
    );
    return 'updated';
  }
  await request(
    pull,
    'POST',
    `/repos/${pull.repository}/issues/${String(pull.number)}/comments`,
    body,
  );
  return 'created';
}
