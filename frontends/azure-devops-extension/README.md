# The pull-request comment on Azure DevOps

An Azure Pipelines task that posts one comment on an Azure Repos pull request: the new violations, the `fix` for each and the architecture diff. A second run edits that comment. The text is what [`rulebearing pr-comment`](https://github.com/benbahrenburg/rulebearing/blob/main/docs/cli.md#the-pull-request-comment) prints, unchanged.

The task needs the `rulebearing` binary on the PATH, from a release after 0.1.3, the first with `pr-comment`:

```yaml
steps:
  - script: npm install --global rulebearing
  - task: RulebearingPrComment@0
```

Run it in a pull-request build, which on Azure Repos is a branch policy's build validation. Give the build service **Contribute to pull requests** on the repository.

| Input | Default | Meaning |
| --- | --- | --- |
| `base` | the pull request's target branch | The revision to compare with. The task fetches the default |
| `config` | the one rulebearing finds | The configuration file |
| `cache` | `true` | Whether to read and write the cached graph of the base |
| `comment` | `update` | `update` edits the earlier comment; `always-new` adds one per run |

- **The comment is a report, not the gate.** The task succeeds whatever the comment says. Gate with `rulebearing cruise`.
- **A repository with .NET** needs `config` to name a configuration with `languages.dotnet.mode: source`: the base commit is checked out, never built, so it has no assemblies to read. The comment's receipt line then says those edges are approximate.
- **The thread is posted closed,** so a policy that waits for every comment to be resolved does not wait for it.
- **Without permission to comment** the task succeeds with a warning. The report is in the build summary, where every run writes it.

## For maintainers

`npm run build` compiles the task into `task/dist/`, and `npm run pack` writes the `.vsix` to `target/vsix/`. Neither publishes. The extension is not on the Marketplace yet: publishing needs a publisher named in `vss-extension.json`, which only the owner can create. The task has been tested against a local server that answers as the REST API does, and not yet on an Azure DevOps organisation.
