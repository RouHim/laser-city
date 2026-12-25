# Contributing

## Commits

This repo uses [Conventional Commits](https://www.conventionalcommits.org/).
Releases are created automatically by semantic-release from the commit
messages, so the commit type decides the version bump:

- `feat`: new feature (minor bump)
- `fix`: bug fix (patch bump)
- `feat!` / `fix!` or `BREAKING CHANGE:` footer: breaking change (major bump)
- `chore`, `docs`, `build`, `ci`, `test`, `refactor`, `style`, `perf`:
  `perf` bumps a patch, the others do not trigger a release

Examples:

```
feat(export): add .xs download button
fix(server): map upstream parse errors to German
chore(ci): add gitleaks step
docs: update README run section
```

Do not bump versions in `Cargo.toml` by hand. semantic-release updates the
crate versions, `Cargo.lock` and `CHANGELOG.md` during the release job.
Each release also publishes `ghcr.io/rouhim/laser-city:vX.Y.Z` and `:latest`
for `linux/amd64`. The versioned image is pushed during `prepare`, before the
release commit and tag; `latest` is pushed by `successCmd` after the GitHub
release succeeds. A failed versioned-image build/push stops the release before
those Git mutations. After the first publish, check the GHCR package visibility:
new packages default to private. For a failed `latest` push, log in to GHCR, run
`./scripts/publish-container.sh X.Y.Z` from the release checkout, and then run
`docker push ghcr.io/rouhim/laser-city:latest`.
Renovate opens dependency PRs with conventional commit titles.

## Development

```sh
# Frontend build (required before running the server from a checkout)
(cd crates/frontend && trunk build)

# Run locally
cargo run -p laser-city-server

# Checks (same as CI)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
docker build --file Containerfile --platform linux/amd64 --tag laser-city:ci .
```

Code, docs and tests are English; UI copy and user-facing error messages are
German. See `AGENTS.md` for the UI workflow and tool diagnosis rules.
