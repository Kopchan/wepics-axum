# Contributing

Thanks for taking the time to improve Wepics Server. This guide covers the
local checks and the commit conventions used in this repository.

## Language

All repository content must be written in English. This applies to source code,
comments, documentation, commit messages, pull request and issue descriptions,
release notes, workflow files, scripts and user-facing strings. Do not add
localized or transliterated text anywhere in the repository. Human contributors
and AI agents working on the project must follow this rule.

## Before you start

The project is driven by [`just`](https://github.com/casey/just). Install `just`
and run the setup recipe once:

```bash
just setup-dev    # Rust (if missing), libvips, FFmpeg/ffprobe, cargo-audit, cargo-outdated, cargo-packager
just doctor-dev   # verify the toolchain and the media tools
```

See [Development](../README.md#development) in the README for the full recipe
reference and the [project structure](../README.md#project-structure).

Work on a branch and open a pull request against `main`. Keep pull requests
focused: one problem, one set of changes.

## Checks

Run these before pushing:

```bash
just check-all    # type-check workspace code, tests and examples
just test         # workspace unit and integration tests
just lint         # Clippy across the workspace with warnings denied
```

CI runs the tests on every push that touches source code, tests, migrations,
workflows, the frontend sources or the build inputs. Documentation-only pushes
skip the Rust suite. Use the `server-*` and `app-*` recipes for scoped checks,
tests and builds. The release workflow only publishes when the version in
`Cargo.toml` has no matching `v<version>` tag, so a normal pull request never
creates a release.

## Commit messages

```text
<type>(<scope>): <summary>

<optional body: why the change is needed>
```

Rules for the summary line:

- imperative mood, lowercase after the colon (`add`, not `added`/`adds`);
- no trailing period;
- at most 72 characters;
- the scope is optional and names the area, not a file.

Use the body to explain the reason and any trade-offs. Wrap it at 72 characters.
Mark a breaking change with `!` before the colon and a `BREAKING CHANGE:` footer.

The repository ships a `commit-msg` hook that validates the subject format and
requires the type to match the changed paths below. Enable it with
`just setup-git-hooks` (also run by `just setup-dev`). The hook checks staged
files, so use normal Git staging; `git commit --no-verify` bypasses it, and
merge/autosquash commits are allowed.

### Types

| Type | When to use |
| --- | --- |
| `feat` | New functionality in the **application source code**. |
| `fix` | Fix in the **application source code**. |
| `perf` | Performance improvement without new functionality. |
| `ci` | Workflows, CI scripts, build and release scripts. |
| `docs` | Documentation: README, guides, comments. |
| `test` | Tests. |
| `refactor` | Code restructuring without changing behavior. |
| `style` | Formatting, whitespace, import order. |
| `chore` | Dependencies, service files, configuration. |
| `release` | Version bump and release bookkeeping. |

`feat`, `fix` and `perf` describe changes under `crates/` (the server, desktop
app, launcher, installer, protocol and paths packages) and the frontend
sources in `web/`. The built SPA/PWA bundle under `crates/server/site/` is
generated output and is not tracked. A fix that lives outside the application
source keeps the type of its area and mentions the fix in the summary, for
example `ci(build): fix the application icon` or `chore: normalize line endings
to fix sqlx migrations`.

### Choosing a type by path

| Path | Type |
| --- | --- |
| `crates/server/**`, `crates/app/**`, `crates/launcher/**`, `crates/manager/**`, `crates/installer/**`, `crates/protocol/**`, `crates/paths/**`, `web/**` (apart from the paths listed below) | `feat`, `fix`, `perf`, `refactor`, `style` |
| `crates/server/migrations/**` | `feat(db)`, `fix(db)`, `refactor(db)` |
| `crates/server/tests/**` | `test` |
| `README.md`, `docs/**`, `*.md` | `docs` |
| `.github/**`, `.githooks/**`, `crates/*/scripts/**`, `justfile`, `Dockerfile`, `docker/**`, `compose.yaml`, `build.rs`, `**/build.rs`, `.dockerignore` | `ci` |
| `Cargo.toml`, `Cargo.lock`, `**/Cargo.toml` (dependencies, versions) | `chore(deps)` / `style(deps)` |
| `Cargo.toml` version bump | `release` |
| `.cargo/**`, `.gitattributes`, `.gitignore`, `.vscode/**` | `chore` |

A commit often touches several areas. Pick the type of the principal change and
describe the rest in the body. Tests that come with a feature stay in the same
commit as the feature. Build, packaging and bootstrap helpers under
`crates/*/scripts/**` use `ci`, like the release helpers in `.github/scripts/**`.

Migrations do not have their own type: `crates/server/migrations/**` is part of the
application schema, so use the type of the change with the `db` scope, for
example `feat(db): add album stats triggers`. A destructive migration also gets
`!` and a `BREAKING CHANGE:` footer.

### Scopes

Scopes are optional. Prefer these names when they fit:

```text
api  config  log  indexer  thumb  transcode  video  web  static
docker  release  deps  build  secure-link  db
```

The `release` type also takes a scope for its special cases: `release(test)` for
a dry-run version bump and `release(cancel)` for a revert.

### Examples

```text
feat(log): add structured logging
fix(indexer): avoid a crash with 200+ files in a folder
perf(indexer): update the index wall lazily
refactor(api)!: remove the capabilities endpoint
feat(db): add album stats triggers
ci: fix the macOS runner, FFmpeg download and AppImage libs
ci(docker): publish the image to GHCR on release
docs: add README and documentation
chore(deps): update dependencies to the latest major versions
release: bump the version to 0.1.2
style(deps): group dependencies in Cargo.toml
```

Avoid `Update stuff`, `fix`, `WIP` or a bare `Logging`: the history is read
without the diff, so the summary has to stand on its own.

## Documentation

Update the docs in the same change that alters behavior:

- user-facing behavior, downloads or configuration overview — `README.md`;
- every configuration field, default and environment variable —
  `docs/CONFIGURATION.md`;
- media tools, bundling and licensing — `docs/MEDIA_TOOLS.md`;
- Docker and GHCR usage — `docker/README.md`.

## Releases

Releases are cut by the maintainers. Do not change the version in `Cargo.toml`
unless you were asked to; release commits use
`release: bump the version to X.Y.Z`. Use `release(test)` when the bump only
checks the release workflow and `release(cancel)` when such a bump is reverted.
The tag `v<version>` triggers `.github/workflows/release.yml`, which builds the
installers and portable archives, publishes the Docker image, creates the
release assets and refreshes the README download links. The release body starts
with a **What's new** section built from the `feat` and `fix` commits since the
previous tag. Entries keep the scope as a short label (`Web: …`), are grouped by
that label, ordered by the number of changed lines and end with the short commit
hash; build, CI, Docker and dependency commits are skipped. The download matrix
and a collapsed verification note follow.

## Local data

Do not commit local runtime data: `crates/server/data/`,
`crates/server/site/`, `crates/server/tools/`, `target/` and the packaged
applications are ignored on purpose. The frontend sources live in `web/`; the
SPA/PWA bundle under `crates/server/site/` is generated by `just web-build`
(or `pnpm --dir web build`) and must not be tracked.