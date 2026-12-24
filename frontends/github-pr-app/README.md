# The pull-request comment on GitHub

An action that posts one comment on a pull request: the new violations, the `fix` for each and the architecture diff. A second run edits that comment. The text is what [`rulebearing pr-comment`](../../docs/cli.md#the-pull-request-comment) prints, unchanged ([ADR-0084](../../docs/adr/0084-the-pull-request-comment-is-rendered-by-the-binary.md), [FR-REACH-02](../../docs/prd.md#fr-reach-02)).

It needs a release after 0.1.3, the first with `pr-comment`. Put the version of that release where `<version>` stands:

```yaml
on: pull_request
permissions:
  contents: read
  pull-requests: write
jobs:
  architecture:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: benbahrenburg/rulebearing@v<version>          # installs the binary and gates
        with:
          args: --config rulebearing.yaml src
      - uses: benbahrenburg/rulebearing/frontends/github-pr-app@v<version>
        if: always()                                        # comment when the gate failed too
```

| Input | Default | Meaning |
| --- | --- | --- |
| `base` | the pull request's base commit | The revision to compare with. The default is fetched when the checkout does not have it |
| `config` | the one rulebearing finds | The configuration file |
| `cache` | `true` | Whether to read and write the cached graph of the base |
| `comment` | `update` | `update` edits the earlier comment; `always-new` adds one per run |
| `github-token` | the workflow's token | The token that comments; it needs `pull-requests: write` |

- **The comment is a report, not the gate.** The step passes whatever the comment says. Gate with `cruise`.
- **A pull request from a fork** gets a read-only token. The step then passes with a warning, and the report is in the job summary, where every run writes it.
- **A repository with .NET** needs `config` to name a configuration with `languages.dotnet.mode: source`: the base commit is checked out, never built, so it has no assemblies to read. The comment's receipt line then says those edges are approximate.
- **Only its own comment is edited.** The action finds it by the first line, `<!-- rulebearing:pr-comment v1 -->`, and by its author.

`dist/` is compiled from `src/` and committed, because GitHub runs what the tag holds. After an edit, run `npm run build` here and commit the result; CI fails when it is stale. `npm test` needs the debug binary (`cargo build -p rb-cli`).
