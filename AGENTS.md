# AGENTS.md

Kubri is a Kubernetes GUI for desktop and browser that covers what k9s does, by keyboard or mouse. One Rust core talks to the cluster; a Tauri desktop app and an axum web server both expose it to one Svelte UI.

`docs/AGENTS.md` is user documentation for Kubri's MCP server, not instructions for you.

## Layout

| Path | What it is |
| --- | --- |
| `crates/kubri-core` | All cluster access (kube-rs). `Kubri` in `src/lib.rs` owns the merged kubeconfig and the connection (`Session` in `session.rs`); every feature adds its `impl Kubri` block in its own module, such as `context.rs`, `guard.rs` or `objects.rs`, so keep `lib.rs` to the struct and its constructors. Tests of `Kubri` itself are in `tests.rs`. Built-in views for custom resources live in `views/`. |
| `crates/kubri-server` | Web mode: axum API (`api.rs`: the call table at `/api/call`, and WebSockets), sign-in (`auth.rs`, OpenID Connect in `oidc.rs`), a Kubri per signed-in person (`team.rs`), audit log (`audit.rs`), Host/Origin guard (`guard.rs`), serves `ui/build`. The API, audit log and guard are a library (`lib.rs`) the desktop app uses too: `remote/` serves its Kubri to the user's approved devices, with pairing, passkeys (`passkey.rs`), sessions, and a passkey confirmation for every change; `Access` (`remote/access.rs`) starts and stops that server's publication through a provider. The program (`main.rs`, feature `server`) adds sign-in, teams and the agents' endpoint. |
| `crates/kubri-mcp` | MCP server (stdio and HTTP) on top of the core. |
| `crates/kubri-remote` | Remote access: providers that make the Kubri on this computer reachable from the user's other devices (`Provider` in `src/lib.rs`; Tailscale Serve and Funnel in `src/tailscale.rs`), and the check of each request that arrives through one (`Gate`). A new provider implements `Provider` and adds a `ProviderKind`. |
| `crates/kubri-cli` | `lint` and `snapshot` commands without a window; both `kubri` and `kubri-server` run them when they are the first argument. `actions/lint` is the GitHub Action around it. |
| `ui/src-tauri` | Desktop app (crate `kubri-desktop`, binary `kubri`): Tauri commands in `src/lib.rs` call the core directly, the call table through `call`; remote access has its commands in `src/remote.rs`. |
| `ui` | SvelteKit + TypeScript (Svelte 5 runes), static SPA shared by both apps. |
| `ui/src/lib/state.svelte.ts`, `ui/src/lib/state/` | The app state `app`: the connection, the page and the details it owns itself; settings, guard rails, pins, favorite port-forwards and the other concerns are stores in `state/`, reached as `app.prefs`, `app.rails`, `app.pins` and so on. |
| `ui/src/lib/api` | The `Backend` interface (`types.ts`) with two implementations: `http.ts` (web) and `tauri.ts` (desktop). `backend.call(name, args)` (`rpc.ts`) runs any call of the core's call table. |
| `docs/` | User documentation, linked from the README. |
| `deploy/` | Manifest and Helm chart (`deploy/helm/kubri`) for running kubri-server in a cluster. |
| `packaging/`, `.github/workflows/release.yml` | Installers, package-manager templates, updater `latest.json`. |
| `bench/speed`, `scripts/` | Speed benchmark against k3s; Playwright UI checks and README screenshots. |
| `site/`, `scripts/demo/` | The website, and the demo snapshot `ui/static/demo.kubri` with the recorder for the live demo (`ui/src/lib/api/replay.ts`); `.github/workflows/pages.yml` publishes both. |

Types the UI sends and receives are written from the Rust types by ts-rs: derive `ts_rs::TS` with `#[ts(export)]` next to `Serialize` or `Deserialize`, run `cargo test`, and commit `ui/src/lib/api/generated/` (CI fails when it is out of date). Fields that serde may leave out (`skip_serializing_if`) need `#[ts(optional)]`. For a request the UI may send with fields left out, add `optional_fields = nullable` to the type's `#[ts(...)]`, and `#[ts(as = "Option<T>", optional)]` on a non-`Option` field that has a serde default. `ui/src/lib/api/types.ts` re-exports them and keeps only types that exist nowhere in the core: the `Backend` interface, terminal sessions and the desktop app's updater. Kubernetes objects are typed in `ui/src/lib/api/kube.ts`: name a field there before reading it, never use `any`.

Backend calls go through one call table, `crates/kubri-core/src/call.rs`: a new call is one line in the table (a method on `Kubri` in its feature module behind it), and the UI runs it as `backend.call('name', { ...args })`, typed from the generated `Request` and `Responses`. Only where the core answers plain JSON (`serde_json::Value`) does `Typed` in `ui/src/lib/api/rpc.ts` name the type the UI reads. Both apps get it through `POST /api/call` and the desktop `call` command, so neither needs a route or a command of its own. A call that changes something needs its name in `call_action` in `crates/kubri-server/src/audit.rs`, one that does not goes in `UNRECORDED` there; a test fails until it is in one of them. Streams (tables, logs, terminals), snapshots as files, the explain key and the agents' server keep their own routes and commands, because they are not plain JSON or differ between the apps. Keep both apps behaving the same.

## Commands

Prerequisites: stable Rust, Node.js 26, pnpm 10 (`packageManager` in `ui/package.json`).

```sh
cd ui && pnpm install --frozen-lockfile
pnpm check            # svelte-check + types
pnpm lint             # ESLint (eslint.config.js)
pnpm test             # vitest
pnpm build            # writes ui/build

# from the repository root
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check      # vulnerabilities, licenses, sources (deny.toml); `cargo install cargo-deny`
cd ui && pnpm audit --prod
node scripts/check-file-sizes.cjs   # root; no source file over 1,000 lines
```

These are exactly what CI (`.github/workflows/ci.yml`) runs. Notes:

- Run `pnpm build` before building `kubri-desktop`: Tauri embeds `ui/build` at compile time and fails if it is missing.
- `kubri-desktop` needs the Tauri system libraries (`libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libayatana-appindicator3-dev librsvg2-dev`). Without them, check the rest with `--exclude kubri-desktop` and say that the desktop crate was not checked.
- CI uses the newest stable Rust, whose clippy can have lints an older local toolchain lacks. Run `rustup update stable` before clippy, or a change that passes locally can fail CI.
- The UI has no formatter config. Do not run Prettier or similar on `ui/`; it would rewrite every file. Match the surrounding style (tabs, single quotes).
- Rust formatting: `rustfmt.toml` sets `max_width = 110`.
- Lints are errors in CI: Clippy's set is `[workspace.lints]` in `Cargo.toml` (limits in `clippy.toml`), the UI's is `ui/eslint.config.js`. They ask for short, flat functions (Rust: 100 lines, cognitive complexity 25; UI: complexity 15, depth 4, 4 parameters), no `any`, no `unwrap`/`expect` outside tests, every promise awaited or marked `void`, and every case of a union handled. Fix a finding instead of silencing it. Where an exception is right, write `#[expect(lint, reason = "...")]` in Rust (never `#[allow]`) or `// eslint-disable-next-line rule -- reason` in the UI.
- `ui/eslint-suppressions.json` lists findings older than the lint rules. It may only shrink: when you fix one, `pnpm lint` fails until you run `pnpm exec eslint . --prune-suppressions`. Never add to it. The `#[expect(clippy::too_many_lines, ...)]` attributes that say "split it with the next change here" are the same for Rust.
- `scripts/check-file-sizes.cjs` lists the files that were over 1,000 lines when the check came, with the lines each may have. Those numbers only go down: split a file that reaches its limit, never raise it.
- A newly published advisory can fail the Dependencies job on any PR. Update the crate or package; only if no fix exists, add the advisory to `ignore` in `deny.toml` with a comment saying why Kubri is not affected. A new dependency needs a license from the `allow` list there.

Running it:

```sh
pnpm tauri dev                         # in ui/: desktop app with hot reload
cargo run -p kubri-server              # root, plus `pnpm dev` in ui/: browser on http://localhost:5173 (Vite proxies /api)
cargo run --release -p kubri-server    # root, after `pnpm build`: production UI on http://127.0.0.1:7878
```

`kubri-server --help` lists its flags (all also read from `KUBRI_*` variables, e.g. `--read-only`, `--ui-dir`).

## Tests

- Rust: unit tests in a `mod tests` at the bottom of the module. `kubri_core::testing::client` is a fake API server that answers and records requests; prefer it over a real cluster.
- UI: `ui/src/lib/*.test.ts` next to the module they test. Keep logic in plain `.ts` modules so it can be tested without rendering components.
- Browser check against the production UI with fixtures: `pnpm build && pnpm preview --port 4189` in `ui/`, then `node scripts/check-ui.cjs <path-to-playwright-module>`.
- Real cluster: k3s with `--disable=traefik --write-kubeconfig-mode=644`, kubeconfig at `/etc/rancher/k3s/k3s.yaml` (see the `e2e` job in `ci.yml`). Use it for anything that only shows against a cluster: logs, exec, port-forward, watches, RBAC.
- End-to-end: `scripts/e2e/` drives the web app against k3s (`node --test scripts/e2e/kubri.test.cjs`, see its README), starts the desktop app (`desktop.cjs`) and uses its remote access from a phone-sized browser with a passkey (`remote.cjs`). CI runs all three. Add a test there when you change a flow that only shows against a cluster.

## Conventions

- **Actions** on objects come from one list, `objectActions` in `ui/src/lib/objects.ts`. The action bar, row menu, details panel, command palette and keys all read it. Add an action there, not in a single view. The menu model is `MenuAction` in `ui/src/lib/menu.ts`; side effects live in `ui/src/lib/actions.ts`.
- **Changes to a cluster** go through the core and call `ensure_writable()` (read-only contexts, `--read-only`, k9s `readOnly`, snapshots, AI-agent rules) and, where an RBAC check fits, `ensure_may()`. Never enforce a guard rail only in the UI.
- **Team mode** (`docs/TEAMS.md`): `Kubri::for_person` makes a Kubri that acts with a signed-in person's own credentials. Anything that would run on the server or use its credentials (adding contexts, plugins, local terminals, agents) refuses with `ensure_local()`. A call or route that changes something needs an entry in `crates/kubri-server/src/audit.rs`, so it reaches the audit log.
- **Remote devices** (`crates/kubri-core/src/device.rs`): `Kubri::for_device` makes a Kubri for a device the user approved, such as a phone, with the rights given at approval. Every call of the call table is classified in `Call::effect` (reads, changes the cluster, or uses this computer), with no catch-all, so a new call does not compile until it is classified; a device never makes a call that uses this computer. Checks that hold outside the call table (contexts the device may see, production, locked contexts) live in the core next to the team and agent rules, never only in a server or the UI.
- **Kubeconfig loading** (`crates/kubri-core/src/kubeconfig.rs`) deliberately mirrors client-go's loader, validation and transport, with kubectl's error messages: a context must work in Kubri exactly when it works in kubectl. Check client-go before changing behavior there.
- **k9s compatibility**: keys, aliases, hotkeys, plugins and skins follow k9s (`crates/kubri-core/src/k9s.rs`, `ui/src/lib/k9s.ts`, `docs/K9S.md`). Do not break an existing k9s key.
- **Errors**: core functions return `kubri_core::Result` with `Error` from `error.rs`. Messages reach users as they are: lowercase, no trailing period, saying what to do where possible ("not connected to a cluster, select a context first").
- **UI text** goes through `t()` from `ui/src/lib/i18n`, with the English text as the key and its German in `de.ts`; `plural()` for counts, and `Phrase.svelte` for a text with a value in bold or as code. Never build a sentence from pieces or compare a translated text in code. `pnpm test` fails when a `t()` text has no German, when German is left over, and when `crates/kubri-core/src/error.rs` changes a message without `ui/src/lib/i18n/errors.ts` (the UI translates the core's errors by their format).
- **Dialogs** are modal `<dialog>`s with `{@attach lightDismiss}` (`ui/src/lib/dismiss.ts`), so a click outside closes them like Esc.
- Keep changes focused. Update the matching page in `docs/` when user-visible behavior changes.

## Writing

- User-facing text (UI, docs, errors, release notes) is plain, short English sentences, without jargon.
- Never compare Kubri with other tools or name competitors in the repository, PRs or commit messages. Describing k9s compatibility, as the README does, is fine.
- Implementation plans are kept outside the repository. `docs/ROADMAP.md` says in plain words what is coming; update it when a release ships or a plan changes.

## Git and pull requests

- Commit as `snake.tech <9079973+snaketech-tu@users.noreply.github.com>` (`git config user.name "snake.tech"` and `user.email` in a fresh clone).
- No AI attribution anywhere: no `Co-Authored-By` or session trailers, no "Generated with" footers in commits, PR bodies or comments, no tool-named branch prefixes. Branches use `feat/`, `fix/`, `docs/` or `release/`.
- Branch off `main` and do not stack PRs: PRs are squash-merged and a stacked PR's base does not retarget.
- Commit and PR titles describe the change in plain words (e.g. "Load kubeconfig files in the app").
- Leave merging to the maintainer unless asked.
- Dependabot (`.github/dependabot.yml`) opens grouped dependency updates every Monday. Third-party actions are pinned to a commit with the version in a comment; Dependabot keeps both current.
- Before reporting work as done, review your own diff (correctness, edge cases, light and dark theme, keyboard flow, tests, docs), fix what you find and rerun the checks.

## Releases

See `docs/RELEASING.md`. In short: set the version in `Cargo.toml` (`[workspace.package]`), `ui/package.json`, `ui/src-tauri/tauri.conf.json` and `deploy/helm/kubri/Chart.yaml` (`version` and `appVersion`), run `cargo check` so `Cargo.lock` follows, add a `CHANGELOG.md` entry, write `.github/release-notes.md`, merge to `main`, then run the Release workflow on `main` with `publish` (`gh workflow run release.yml --ref main -f publish=true`, or the Actions API). It refuses a version that is already released, builds the installers and the image into a draft, and publishes it, which creates the tag, once everything is attached. With `-f beta=true` instead of `publish`, the same run publishes the next beta of that version (`vX.Y.Z-beta.N`) as a pre-release for the desktop app's beta channel and the `beta` image.
