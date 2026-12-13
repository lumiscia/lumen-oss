# Changesets

This directory stores release notes for package changes.

Run `pnpm changeset` when a change should be released. The manual Version Packages workflow runs `pnpm release:version` to apply pending changesets, sync the Rust workspace version to the TypeScript package version, refresh lockfiles, and open a version PR. After that PR merges, the manual Release workflow builds generated bindings, runs `cargo publish --workspace`, publishes npm packages, tags the release, and creates a summarized GitHub Release.

A new release line also gets its schema version from the Version Packages workflow, which runs `just set-schema-version` when the new `major.minor` differs from the engine's.

## Integration betas

Run both workflows on `main`. Leave the beta inputs blank for stable releases.

1. Wait for CI on the latest push to `integration/X.Y.Z`. Run **Version Packages** with `beta` set to the full version, for example `0.8.0-beta.0`. Each subsequent beta uses the previous beta tag to establish the sequence.
2. The workflow creates a version commit on `changeset-release/beta-<run ID>` from the tested integration commit. It records the commit in the run's `beta-commit` artifact and starts CI, Dry Release and CLI there. Keep the promotion PR in draft.
3. Once all three checks pass, run **Release** with `beta_run` set to the Version Packages run ID. The CLI binaries, crates, npm packages and GitHub prerelease all use that exact commit. Changesets publishes to the npm `beta` tag. For a partial publish, retry the same run ID and use `exclude` for crates already published.

Only the candidate contains prerelease state. Never merge it. For stable, promote the integration branch with its pending changesets and use the normal version PR on `main`.

Compositions declare the same `lumenSchemaVersion` in every prerelease of a line as in its release, so a schema change between two prereleases is not detected from the document.
