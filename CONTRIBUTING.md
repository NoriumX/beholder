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

1. Enable Actions in both source repositories and the public `JavierGaMa/homebrew-tap`. Land the tap's **Update downloads** workflow on `main` first. The workflow requests `contents: write` and needs to push updates directly to the tap's `main`. Check the tap's rules if pushes require approval.
2. Create a fine-grained personal access token for **JavierGaMa → Only select repositories → homebrew-tap**. Grant **Contents → Read and write**. Save it as the repository secret `TAP_TOKEN` under **Settings → Secrets and variables → Actions** in each private repository. Renew it before it expires. The public tap uses its own `GITHUB_TOKEN`.
3. Keep the original `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in Beholder. Keep the original Android signing secrets in BeholdersApk. Never put either signing key in the tap.
4. Once the release workflows and version changes are on the intended source commits, push a matching `vX.Y.Z` tag in each private repository. The first tags are `v1.7.1` for macOS and `v0.6.1` for Android. Increment Android's `versionCode` on each release.
5. Check **Release** in the source repository and **Update downloads** in the tap. Confirm the [download links](https://github.com/JavierGaMa/homebrew-tap) and the applicable [macOS](https://raw.githubusercontent.com/JavierGaMa/homebrew-tap/main/updates/macos.json) or [Android](https://raw.githubusercontent.com/JavierGaMa/homebrew-tap/main/updates/android.json) manifest work while signed out.

The source workflows publish only the selected assets. Public tags point to the tap's own history. The tap computes DMG checksums, embeds both Tauri signatures in the macOS manifest and checks the Android metadata against the APK. If a release exists but the refresh failed, run **Update downloads** manually on `main` with its public tag, such as `macos-v1.7.1`. Use a new version for a changed build.

Existing installations still query the old repositories. Once the new downloads are live, upgrade through Homebrew or replace the app from the DMG. On Android install the signed APK over the existing signed release. Subsequent updates use the public manifests.

## Areas

- **Rust crates** live under `crates/` — capture (`bh-proxy`), device control (`bh-device`), PKI (`bh-ca`), and domain types (`bh-core`)
- **Frontend** is feature-based under `src/features/`
- **Docs** live in `docs/` (VitePress) — `npm run docs:dev` to preview

## Reporting bugs

Run **Emulators → Doctor** on the failing emulator and include its output. Error boxes in the app include a copy button for exact messages.
