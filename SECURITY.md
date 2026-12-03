# Security

## Reporting a problem

Please report security problems privately, not in a public issue: open the
repository's **Security** tab and choose **Report a vulnerability**. You'll get
an answer as soon as possible, and credit in the fix if you want it.

## What the app does, so you can check it

- **Runs only on your computer.** The desktop app opens no network port: its
  window talks to the app through a private `app://` address (`src/desktop.rs`).
  The browser version (`chess-analyzer serve`) listens on `127.0.0.1:8080`, so
  other devices can't reach it, and it refuses requests from other websites
  (it checks the `Host` and `Origin` headers).
- **Talks to three sites only:** `api.chess.com` and `lichess.org` to download
  the games of the username you type, and `lichess1.org` for piece images and
  sounds. No accounts, no analytics, nothing about you is uploaded.
- **Strict browser policy.** Every page is sent with a Content Security Policy
  that lets it run only its own script (`static/app.js`) and style
  (`static/app.css`); see `SECURITY_HEADERS` in `src/web.rs`.
- **Plain source.** No minified or generated code: the page is three readable
  files in `static/`, the server is the Rust code in `src/`.
- **Checked on every change.** GitHub runs the tests, lints and `cargo audit`
  (known vulnerabilities in the libraries used) on each push; see
  `.github/workflows/ci.yml`.
- **Reproducible downloads.** Installers are built by GitHub Actions from this
  public code (`.github/workflows/release.yml`), with Stockfish downloaded from
  its official releases. Each release has `SHA256SUMS-*.txt` files: compare them
  with `sha256sum -c SHA256SUMS-linux-x86_64.txt` (Linux) or
  `Get-FileHash <file>` (Windows PowerShell).
- **Signed build provenance** (from v0.1.3). GitHub signs a statement that each
  installer was built by `release.yml` from a given commit of this repository,
  so a file can't have been swapped on someone's computer. Check one with the
  [GitHub CLI](https://cli.github.com):
  `gh attestation verify chess-analyzer_0.1.3_x64-setup.exe --repo skullbyte/chess-analyzer`.
