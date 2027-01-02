# Agent Instructions

Read and follow `docs/CONTRIBUTING.md` before changing anything in this repository.
It is the source of truth for local checks, documentation and commit rules.

## Language

All repository content must be written in English: source code, comments,
documentation, commit messages, pull request and issue descriptions, release
notes, workflow files, scripts and user-facing strings. Never add Russian or
any other non-English text to the repository.

## Commits

Follow the Conventional Commits format from `docs/CONTRIBUTING.md`:

- summary in imperative mood, lowercase after the colon, no trailing period,
  at most 72 characters;
- `feat`, `fix`, `perf`, `refactor` and `style` are only for application source
  paths (`crates/server/**`, `crates/app/**`, `crates/launcher/**`,
  `crates/manager/**`, `crates/installer/**`, `crates/protocol/**`,
  `crates/paths/**`, `web/**`);
- workflow, script, Docker, build, hook and release-infrastructure changes use
  `ci` (or `chore` for configuration such as `.gitattributes`);
- documentation changes use `docs`;
- migrations use `feat(db)`, `fix(db)` or `refactor(db)`;
- `feat` and `fix` must not be used for changes that only touch `.github/**`,
  `crates/*/scripts/**`, `docker/**`, docs or other non-application paths.

A `commit-msg` hook enforces these rules. Enable it with
`just setup-git-hooks` (also run by `just setup-dev`) and do not bypass it with
`--no-verify`.

## Checks

Run `just check-all`, `just test` and `just lint` before pushing when the
change touches Rust code. Keep documentation in the same change as behavior
changes, as described in `docs/CONTRIBUTING.md`.
