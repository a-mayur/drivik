# Contributing

Thanks for helping. Drivik aims to stay small, private and easy to run, so please open an issue to discuss larger
changes before writing code.

## Development

See [Building from source](README.md#building-from-source) in the README. Before sending a pull request, run:

```bash
cd web && npm run check && npm run build && cd ..
```

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

For changes to the web app, also run the end-to-end test in `tests/e2e`, as described in
[Building from source](README.md#building-from-source).

## Guidelines

- Keep changes focused. One topic per pull request.
- No new outbound network calls. Drivik must work with no internet access.
- No new runtime dependencies without a clear reason.
- Fail loudly on bad configuration rather than guessing.
- Record security-relevant actions in the audit log.

## License

Drivik is licensed under the AGPL-3.0-or-later. By contributing, you agree that your contribution is licensed under
the same terms.
