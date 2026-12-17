# Contributing to Beholder

Thanks for considering a contribution.

## Setup

```bash
npm install
npm run tauri dev
```

## Workflow

1. Fork and create a branch for your change
2. Keep commits as focused work units: `type(scope): subject` — imperative, lowercase, max 50 characters
3. Ship new behavior with tests:
   - Rust: `cargo test --workspace`
   - Frontend: `npm test` plus `npm run check` and `npm run lint`
4. Open a pull request describing what changed and why

## Local checks for main

To enable the pre-push check for this clone, run the command below from the repository root. If you already use a custom hooks directory, call `.githooks/pre-push` from your existing hook instead.

```bash
git config --local core.hooksPath .githooks
```

This hook checks the destination ref, including pushes from a feature branch to `main`. It blocks deletion and non-fast-forward updates. For a code change, check out the commit you intend to push and keep build inputs clean. The hook runs these checks once per push.

- Frontend changes run `npm run check`, `npm run lint` and `npm test`.
- Rust and Tauri changes run `cargo check --workspace --locked` and `cargo test --workspace --locked`.
- Shared build inputs run both sets. Documentation-only changes, topic branches and standalone tags skip them.

This is a local safeguard. Other clones, GitHub edits and pushes with hooks disabled can bypass it. Push release tags together with a validated main update or tag a commit already on main.

The macOS release workflow builds the sidecar, frontend and app for Apple Silicon and Intel, packages the DMGs and signs the updater archives. `npm run build` only bundles the frontend with Vite. Use `npm run check` for a standalone TypeScript check.

## Areas

- **Rust crates** live under `crates/` — capture (`bh-proxy`), device control (`bh-device`), PKI (`bh-ca`), and domain types (`bh-core`)
- **Frontend** is feature-based under `src/features/`
- **Docs** live in `docs/` (VitePress) — `npm run docs:dev` to preview

## Reporting bugs

Run **Emulators → Doctor** on the failing emulator and include its output. Error boxes in the app include a copy button for exact messages.
