# Wepics Web Client

Vue 3 + Vite frontend for Wepics.

## Layout

```text
config/             Vite, TypeScript and ESLint configuration
  env/              tracked environment examples (.env.development, .env.production)
index.html          Vite HTML entry point
public/             static assets copied as-is into the build
src/                Vue application sources
```

Put local overrides in `config/env/*.local` (for example
`config/env/.env.development.local`); those files are ignored by Git.

## Development

```sh
corepack enable
pnpm install
pnpm dev
```

## Build

The production build is written to `crates/server/site/`:

```sh
pnpm build
```

## Checks

```sh
pnpm typecheck
pnpm lint
```

## Just recipes

The repository uses [`just`](https://github.com/casey/just). Inside this
directory you can use the local recipes without the `web-` prefix:

```sh
just install
just dev
just dev-host
just build
just preview
just run       # alias for preview
just typecheck
just lint
```

From the repository root use the `web-*` wrappers or invoke the module
directly:

```sh
just web-install
just web-dev
just web-dev-host
just web-build
just web-preview
just web-run   # alias for web-preview
just web-typecheck
just web-lint
just web::build
just --list web
```

This file is also loaded as the private `web` module by the root justfile.
Root combined recipes are not available from inside `web/`.
