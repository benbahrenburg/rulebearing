// The pull request's threads over the Azure DevOps REST API: find the earlier comment, then edit
// or add.
//
// Plan: docs/plans/pending/0004-wave-4-reach.md, Step 8. Decision:
// docs/adr/0084-the-pull-request-comment-is-rendered-by-the-binary.md.
import { MARKER } from '../../github-pr-app/src/inputs.js';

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
  /** The organisation's address, `System.CollectionUri`, with its trailing slash. */
  readonly collection: string;
  readonly project: string;
  readonly repository: string;
  readonly id: string;
  readonly token: string;
}

interface Thread {
  readonly id: number;
  readonly isDeleted?: boolean;
  readonly comments?: readonly {
    readonly id: number;
    readonly content?: string;
    readonly isDeleted?: boolean;
    readonly author?: { readonly id: string };
  }[];
}

async function request(
  pull: PullRequest,
  method: string,
  path: string,
  body?: unknown,
): Promise<unknown> {
  const response = await fetch(`${pull.collection}${path}`, {
    method,
    // An expired token is answered with a redirect to a sign-in page, which is not an answer.
    redirect: 'manual',
    headers: {
      accept: 'application/json',
      authorization: `Bearer ${pull.token}`,
      'content-type': 'application/json',
    },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
  const text = await response.text();
  if (!response.ok) {
    throw new ApiError(
      response.status,
      `Azure DevOps answered ${String(response.status)} to ${method} ${path}: ${text.slice(0, 300)}`,
    );
  }
  return JSON.parse(text);
}

function threadsPath(pull: PullRequest): string {
  const [project, repository] = [pull.project, pull.repository].map(encodeURIComponent);
  return `${project ?? ''}/_apis/git/repositories/${repository ?? ''}/pullRequests/${pull.id}/threads`;
}

/** The thread and comment that carry the marker and were written with this token's identity. */
async function find(pull: PullRequest): Promise<{ thread: number; comment: number } | undefined> {
  const { value } = (await request(pull, 'GET', `${threadsPath(pull)}?api-version=7.1`)) as {
    value: Thread[];
  };
  const marked = value
    .filter((t) => t.isDeleted !== true)
    .flatMap((t) => {
      const first = t.comments?.[0];
      return first?.isDeleted !== true && first?.content?.startsWith(MARKER)
        ? [{ thread: t.id, comment: first.id, author: first.author?.id }]
        : [];
    });
  if (marked.length === 0) return undefined;
  const { authenticatedUser } = (await request(
    pull,
    'GET',
    '_apis/connectionData?api-version=7.1-preview',
  )) as { authenticatedUser: { id: string } };
  return marked.find((m) => m.author === authenticatedUser.id);
}

/** Posts `body`: over the earlier comment with `update`, as a new thread otherwise. */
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
      `${threadsPath(pull)}/${String(earlier.thread)}/comments/${String(earlier.comment)}?api-version=7.1`,
      { content: body },
    );
    return 'updated';
  }
  await request(pull, 'POST', `${threadsPath(pull)}?api-version=7.1`, {
    comments: [{ parentCommentId: 0, content: body, commentType: 'text' }],
    // Closed, so a branch policy that waits for every comment to be resolved does not wait for a report.
    status: 'closed',
  });
  return 'created';
}
