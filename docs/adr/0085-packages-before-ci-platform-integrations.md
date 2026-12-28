# ADR-0085: Packages that build pipelines call come before integrations with a CI platform

- **Status:** Accepted (2026-12-27, by the owner)
- **Date:** 2026-12-27
- **Derives from:** the owner's decision of 2026-12-27; [ADR-0021](0021-agent-surface-cli-first.md) (the command line comes first); [ADR-0039](0039-plans-and-design-kept-local.md) (plans are kept local, so the decision is recorded here)
- **Constrains:** `docs/plans/pending/0004-wave-4-reach.md` (sub-wave 4B and the exit checklist), `docs/plans/pending/0012-wave-12-ci-platform-integrations.md`, `frontends/github-pr-app/`, `frontends/azure-devops-extension/`
- **Requirements:** [FR-REACH-02](../prd.md#fr-reach-02), [FR-DIST-01](../prd.md#fr-dist-01), [FR-DIST-03](../prd.md#fr-dist-03), [FR-DIST-04](../prd.md#fr-dist-04)

## Context

Sub-wave 4B of [plan 0004](../plans/pending/0004-wave-4-reach.md#wave-4b-the-pull-request-app-and-the-azure-devops-extension) delivers three things: the `rulebearing pr-comment` command, a GitHub action that posts what it prints, and an Azure DevOps extension that does the same. The command and both front-ends are on `main`. What is left is work on the two platforms: a live workflow with a write permission, a run on an Azure DevOps project, and two Marketplace listings.

That work serves one CI platform at a time. A package on npm, NuGet, PyPI, Maven Central or crates.io works in every build pipeline, and so does the command line.

## Decision

**The goal is libraries and tools that others use in their own build pipelines.** The pending plans that deliver them keep their scope: the Maven plugin and the JUnit 5 adapter in plan 0006, and `cargo rulebearing` and the `tests!` macro in plan 0008.

**The GitHub action and the Azure DevOps extension move to [plan 0012](../plans/pending/0012-wave-12-ci-platform-integrations.md), wave 12.** It starts when the owner says so. Plan 0004's exit checklist no longer asks for the comment on two platforms; plan 0012's does.

**`pr-comment` stays in plan 0004 as delivered.** It prints Markdown and sends nothing, so any pipeline can post its output.

**Nothing merged is removed.** Both front-ends stay in the repository, and CI keeps building and testing them. The root `cruise` action that wave 1 shipped stays supported.

## Consequences

- [FR-REACH-02](../prd.md#fr-reach-02) remains a requirement, met in wave 12.
- Plan 0004 can close without a Marketplace publisher or an Azure DevOps project. Its adoption criterion is unchanged.
- Until wave 12, a team that wants the comment runs `pr-comment` and posts the file with its platform's own client.

## Alternatives considered

- **Leave the work in plan 0004, marked as deferred.** That plan could then not close until work nobody has scheduled was done. Rejected.
- **Remove the two front-ends.** They are built and tested, and wave 12 would have to write them again. Rejected.
