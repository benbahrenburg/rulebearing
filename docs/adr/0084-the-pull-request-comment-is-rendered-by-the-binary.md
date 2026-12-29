# ADR-0084: The pull-request comment is rendered by the binary, and two dependency-free front-ends post it

- **Status:** Accepted (2026-12-29, by the owner: "accept the proposed ADRs"; proposed 2026-12-24)
- **Date:** 2026-12-24
- **Derives from:** [plan 0004, Steps 6 to 8](../plans/pending/0004-wave-4-reach.md#22-steps-for-sub-wave-4b-the-pull-request-app-and-the-azure-devops-extension) and its [§ 1.6](../plans/pending/0004-wave-4-reach.md#16-interfaces-and-contracts-this-wave-freezes) (the comment body and the four inputs); [plan 0012](../plans/pending/0012-wave-12-ci-platform-integrations.md), where Steps 7 and 8 moved ([ADR-0085](0085-packages-before-ci-platform-integrations.md)); [design § The developer relations hat](../artifacts/design.md#the-developer-relations-hat-the-first-ten-minutes-and-the-brownfield-repo); [ADR-0015](0015-stable-violation-id.md); [ADR-0025](0025-ci-and-supply-chain-hardening.md)
- **Constrains:** `crates/rb-report/src/pr_comment.rs`, `crates/rb-cli/src/cmd/pr_comment.rs`, `frontends/github-pr-app/`, `frontends/azure-devops-extension/`
- **Requirements:** [FR-REACH-02](../prd.md#fr-reach-02), [NFR-SEC-01](../prd.md#nfr-sec-01)

## Context

Plan 0004 freezes the body of the comment (a marker, the `diff` Markdown, a fix per new violation with an `explain` link, a receipt line) and the four inputs of both front-ends. It leaves four things open:

1. GitHub refuses a comment over 65,536 characters, and a large change can list more edges than that.
2. The plan sends the `explain` link to "the docs site's rule page, `#<rule-name>`". The site has no such page, and it cannot have one for a rule a user's own repository defines.
3. The plan names `@actions/github`. An action referenced by tag runs what is committed, so each runtime dependency would be bundled into a committed file that nobody can review.
4. A pull request from a fork gets a read-only token, so its run cannot comment.

## Decision

**The binary writes the whole body.** `rulebearing pr-comment --base REF` compares as `diff --base` does and prints the comment. It sends nothing. The front-ends find a comment by its marker and post the text unchanged.

**The body is at most 65,000 bytes.** Past that, every table and the fix list is cut to the same number of rows (200, 50, 10, 1, then none) until the body fits. The counts stay whole and each shortened table says how many rows it leaves out.

**The `explain` link goes to the command's documentation, beside the command to run.** The text is `rulebearing explain <rule>`, which prints the rule's own reason and edges from the reader's checkout.

**The front-ends have no runtime dependency.** Both use Node's `fetch` against the platform's REST API. Their compiled JavaScript is committed under `dist/`, one readable file per source file, and CI fails when it differs from a fresh build.

**Only a comment by the same author is updated.** The marker is public text, so anyone can write a comment that carries it. On GitHub the front-end updates a marked comment only when its author is a bot, or the user the token belongs to. On Azure DevOps it does so only when the author is the identity the token belongs to.

**A token that may not comment is a warning.** The GitHub front-end writes the body to the job summary on every run, and a 403 when posting is a warning that names the missing permission. The comment is a report, and the gate is `cruise`. Every other failure fails the step.

## Consequences

- The base is a checkout that is never built, so a repository with .NET comments from source mode, through a configuration the `config` input names, and the receipt says the edges are approximate. [ADR-0011](0011-read-dotnet-assemblies-not-source.md) keeps source mode out of the gate, which the comment is not.
- Both platforms show the same text, and one byte-compared fixture covers it.
- `pr-comment` needs a release after 0.1.3; the front-ends fail with the binary's own message on an older one.
- GitHub lists one action per repository, the `action.yml` at its root, which is the `cruise` action. The comment action is used by path, `benbahrenburg/rulebearing/frontends/github-pr-app@<tag>`. A listing of its own would need its own repository, which is the owner's decision.
- Publishing the Azure DevOps extension needs a Marketplace publisher, which is the owner's to create.

## Alternatives considered

- **Add the comment to the root action.** One action would then need `pull-requests: write` for every user of the gate. Rejected.
- **Render the body in TypeScript from `diff --output-type json`.** Two renderings, one per platform, would drift. Rejected.
- **Bundle `@actions/github`.** It saves two requests' worth of code and adds a bundled dependency tree to a committed file. Rejected.
