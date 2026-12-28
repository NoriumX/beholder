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

## Public releases

1. Enable Actions in both source repositories and the public `NoriumX/homebrew-tap`. Land the tap's **Update downloads** workflow on `main` first. The workflow requests `contents: write` and needs to push updates directly to the tap's `main`. Check the tap's rules if pushes require approval.
2. Create a fine-grained personal access token with **NoriumX** as its resource owner, limited to **Only select repositories → homebrew-tap**. Grant **Contents → Read and write**. Save it as the repository secret `TAP_TOKEN` under **Settings → Secrets and variables → Actions** in each source repository. Renew it before it expires. The public tap uses its own `GITHUB_TOKEN`, plus the Cloudflare R2 variable and secrets listed in its README.
3. Keep the original `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in Beholder. Keep the original Android signing secrets in BeholdersApk. Never put either signing key in the tap.
4. Once the release workflows and version changes are on the intended source commits, push a matching `vX.Y.Z` tag in each private repository. The first tags are `v1.7.1` for macOS and `v0.6.1` for Android. Increment Android's `versionCode` on each release.
5. Check **Release** in the source repository and **Update downloads** in the tap. Confirm the links on [apps.noriumx.org](https://apps.noriumx.org/#beholder) and the applicable [macOS](https://downloads.noriumx.org/beholder/macos.json) or [Android](https://downloads.noriumx.org/beholder/android.json) manifest work while signed out.

The source workflows publish only the selected assets. Public tags point to the tap's own history. The tap copies every release to `downloads.noriumx.org`, computes DMG checksums, embeds both Tauri signatures in the macOS manifest and checks the Android metadata against the APK. If a release exists but the refresh failed, run **Update downloads** manually on `main` with its public tag, such as `macos-v1.7.1`. Use a new version for a changed build.

The tap moved from `JavierGaMa/homebrew-tap` to `NoriumX/homebrew-tap`. Beholder up to 1.7.2 and the Android app up to 0.6.1 still ask the old address, and GitHub redirects them, so the tap keeps its own releases and manifests. Never create another repository with the old name, because that ends the redirect and those installations stop updating.

## Areas

- **Rust crates** live under `crates/` — capture (`bh-proxy`), device control (`bh-device`), PKI (`bh-ca`), and domain types (`bh-core`)
- **Frontend** is feature-based under `src/features/`
- **Docs** live in `docs/` as plain Markdown and are published at [apps.noriumx.org](https://apps.noriumx.org/beholder/docs/). List new pages in `docs/index.md`

## Reporting bugs

Run **Emulators → Doctor** on the failing emulator and include its output. Error boxes in the app include a copy button for exact messages.
