# Contributing

Thanks for helping improve Lumen.

## Development

Install dependencies:

```bash
pnpm install
```

Before opening a pull request, run:

```bash
pnpm check
pnpm test
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test
```

Run `pnpm lint:rust <base>` from the repository root with the branch or commit your changes build on. CI runs ast-grep on Rust changes relative to the first parent of the PR merge commit. It compares findings in the changed files so existing violations can be fixed incrementally.

Keep behavior on the type that owns it. Prefer validated constructors, enums for mutually exclusive choices and consuming methods for one-way transitions. Use `TryFrom` for conversions that can fail. Keep implementation details private. Explain necessary module-level production functions with `// free-fn: ...` above the signature. Entry points, procedural macros and WASM exports are exempt. Give lint suppressions a `reason = "..."` and explain unsafe blocks with `// SAFETY: ...`.

Test an observable outcome. Prefer extending a fixture that already exercises the behavior. Keep compile-only cases in `*.types.ts` under a type-checked test directory. Oxlint checks focused and disabled Vitest cases and malformed assertions. Clippy requires a reason for ignored Rust tests.

Windows development has basic CI coverage for TypeScript package builds and pure Rust crates that do not require local FFmpeg or renderer system libraries. Native renderer/server development is still Linux/macOS first; see [`docs/windows.md`](docs/windows.md) for the current Windows setup path and known gaps.

Generated definitions and migrations should not be edited by hand. Use the generator commands in the `justfile`. CI runs `just verify-definitions` to make sure committed files in `definitions/` match the Rust node definitions.

WASM bindings are generated into `packages/lumen-preview/wasm` with:

```bash
just wasm-bindings-debug
pnpm --filter @lumiscia/lumen-preview build
```

The second command bundles the generated JavaScript into the pre-built preview worker, so it has to follow every regeneration. The first compiles the Rust WASM crate for local development and can take a long time on a clean checkout. Run it when working on WASM-facing code, binding exports, or preview examples. Do not add handwritten binding stubs to make local TypeScript checks pass.

## Scope

This repository contains the open renderer, schema, TypeScript package, and self-hostable runtime pieces. Hosted platform features such as billing, team auth, dashboards, and managed storage are intentionally outside this repository.
