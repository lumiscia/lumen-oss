# Repository Guidelines

## Tooling

- Use `pnpm` for TypeScript workspace tasks.
- Run `pnpm install` after pulling remote changes and before starting work if dependencies may have changed.
- Use the root `oxfmt`/`oxlint` scripts while developing:
  - `pnpm format` to apply formatting
  - `pnpm format:check` to verify formatting
  - `pnpm lint` to run Oxlint
- Run `just ready` before publishing substantial changes.
- Generated TypeScript definition files must be regenerated with `just generate-types`; do not hand-edit generated outputs.
- WASM bindings are generated into `packages/lumen-preview/wasm` with `just wasm-bindings-release`. This compiles the Rust WASM crate and can take a long time, especially on a clean checkout, so run it only when binding output or WASM-facing code needs to be validated.

## Definitions

- Lumen schema and node metadata live under `definitions/`.
- Treat `definitions/composition.schema.json` as the source input for SDK type generation.
- Regenerate definitions with `just generate-definitions` after changing Rust node schemas, and use `just verify-definitions` to check that committed definitions are fresh.
- Keep generated SDK types in `packages/lumen-types/src/generated/`.
- If generated output is wrong, fix the generator or the upstream definitions rather than patching generated code by hand.

## Package Boundaries

- `packages/lumen-types` owns shared generated and hand-written public TypeScript types.
- `packages/lumen-shared` owns the dependency-free composition builder.
- Future runtime SDK packages should consume `@lumiscia/lumen-types` instead of duplicating schema-derived types.

## Code Style

- Prefer explicit exported types for public SDK surfaces.
- Keep generated code deterministic and stable across runs.
- Avoid introducing runtime dependencies into type-only packages unless they are truly needed.
- Keep package exports narrow and intentional.
- Do not rely on pre-commit hooks; CI is the source of truth for formatting, linting, tests, and builds.
- If the `lumen-preview` wasm imports fail during local TypeScript checks, generate the bindings with `just wasm-bindings-debug` rather than adding handwritten stubs.

## Git

- Do not revert unrelated changes.
- Commit messages should follow the style used in the Lumen repos, for example:
  - `chore: update generated types`
  - `feat(types): add composition types`
  - `fix(node): update schema references`
- Add a changeset with `pnpm changeset` to any PR that should be released. Rust-only changes need one too, because the Rust workspace version follows the fixed TypeScript package group; name `@lumiscia/lumen-preview` for them.
- Squash individual fix and feature PRs when asked to merge them.

## Release branches

- Start work from the intended PR base. Small patches usually target `main`. For batched patches, minor releases, and major releases, branch from and target `integration/X.Y.Z` for the intended release. Check the active integration branches before choosing a base.
- Fix shared bugs on the oldest affected active line first. After a patch ships, merge `main` forward into each newer integration branch by PR. If conflicts need resolving, use `sync/main-into-X.Y.Z` and preserve the merge commit.
- Keep patches compatible with the existing composition schema. Use patch changesets for fixes. For internal source edits with no release impact, use `pnpm changeset --empty`. Leave package and schema version bumps to Version Packages on `main`.
- Integration PRs run a lightweight release check. Run focused tests before merging and check full CI on the latest integration push before promotion.
- Promote to `main` by PR with full CI. Merge the promotion with a merge commit, so each fix keeps its signed commit; a rebase merge recreates them unsigned. The PR title becomes the merge commit's title, so make it a Conventional Commit that names the promotion, such as `chore: promote integration/0.7.1 to main`, not a `fix` or `feat`. Run both release workflows on `main`. For betas, give Version Packages the full beta version from the integration line, then give Release its run ID. Keep prerelease state off both branches.
