# Front-ends that report where agents already look

The first two read the same `rulebearing.yaml` and the same cached graph as the gate, so neither can disagree with it ([design § Two front-ends that will matter more than the MCP server](../docs/artifacts/design.md#two-front-ends-that-will-matter-more-than-the-mcp-server); [ADR-0021](../docs/adr/0021-agent-surface-cli-first.md); [FR-DIST-04](../docs/prd.md#fr-dist-04)).

| Directory | What | Lands in |
| --- | --- | --- |
| [eslint-plugin-rulebearing/](eslint-plugin-rulebearing/README.md) | one rule, `rulebearing/boundaries`, that asks the cached graph `can-import` for each import statement and reports inline, in the words of the gate's `junit` message | [Wave 2, 2G](../docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#213-step-13-worktree-aware-cache-and-the-eslint-plugin-2g) |
| [Rulebearing.Analyzer/](Rulebearing.Analyzer/README.md) | a Roslyn analyzer that evaluates `forbidden` path rules and element rules on the semantic model at compile time, reports `RB0001` and `RB0002` with the `fix` as the message, names in `RB0003` each rule it leaves to `cruise`, and is held to the gate's findings on the sample fixture and every .NET oracle | [Wave 3, 3F](../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#26-steps-for-sub-wave-3f-the-roslyn-analyzer-and-rb-node) |
| [github-pr-app/](github-pr-app/README.md) | a GitHub action that posts `rulebearing pr-comment` on the pull request, one comment updated in place | [Wave 12, 12A](../docs/plans/pending/0012-wave-12-ci-platform-integrations.md#21-step-1-the-github-action-12a) |
| [azure-devops-extension/](azure-devops-extension/README.md) | the same as an Azure Pipelines task, for Azure Repos pull requests | [Wave 12, 12B](../docs/plans/pending/0012-wave-12-ci-platform-integrations.md#22-step-2-the-azure-devops-extension-12b) |

The last two are parked until wave 12 ([ADR-0085](../docs/adr/0085-packages-before-ci-platform-integrations.md)): CI builds and tests them, and neither is published. `rulebearing pr-comment` prints the same comment in any pipeline ([cli.md](../docs/cli.md#the-pull-request-comment)).
