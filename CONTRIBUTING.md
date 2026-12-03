# CONTRIBUTE / DRUCKWERK

Keep generated binaries, logs, local
credentials and specimen data out of Git. Use dummy data in examples.

1. Fork, create a branch, and make a focused change.
2. Run `cargo test --locked` and
   `cargo build --release --locked` after generating/committing Cargo.lock.
3. Describe the behavior, test results and any hardware assumptions in the PR.
4. For USB changes, include sanitized traces and exact model, tape, OS and
   physical cut/scan results. Never claim a model works from compilation alone.

By contributing, you agree to license contributions under the project's
GPL-3.0-only terms, subject to your authority to do so. Identify external
code and its license; preserve notices. Do not copy incompatible code.
