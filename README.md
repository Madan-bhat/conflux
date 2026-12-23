# Conflux

Open-source download engine that combines multi-interface bandwidth
aggregation with dynamic HTTP range segmentation. The desktop app also
accepts magnet links and `.torrent` files. Torrent pieces use the same chunk
map as HTTP range downloads.

The production stack is Rust, Tokio, SQLite, and later Tauri 2 with a native
WebView. There is no Electron or Node.js runtime.

## Status

Phase 1 audit and a Phase 2/3 engine are in this tree. Local tests cover
interface bind, dynamic segmentation, resume, and SHA-256 integrity. The
desktop UI is a Tauri 2 window over the same engine. Measured numbers are in
`docs/TEST_RESULTS.md`.

## Layout

- `crates/conflux-engine` — download library
- `crates/conflux-cli` — command-line driver
- `crates/conflux-testserver` — controlled local origin
- `app/` — Tauri 2 + React desktop UI
- `ARCHITECTURE.md` — design
- `docs/AUDIT.md` — Plexo and Prism audit
- `docs/SCHEDULING.md` — scheduler
- `docs/LIMITATIONS.md` — honest limits

## Build

```bash
cargo test --workspace
cargo run -p conflux-cli -- interfaces
cargo run -p conflux-testserver -- --port 8765 --size 8M --throttle 2M
cargo run -p conflux-cli -- download http://127.0.0.1:8765/file --out /tmp/conflux.bin --interfaces lo0
```

Desktop UI:

```bash
cd app
npm install
npm run tauri dev
```

## GitHub Actions

Pushes and pull requests to `main` run engine tests, a frontend build, and a
macOS Apple Silicon desktop build. The `.dmg` is uploaded as a workflow
artifact.

A tag such as `v0.1.0` starts the release workflow and opens a draft GitHub
release with Apple Silicon and Intel builds. Those builds are ad-hoc signed.

## License

MIT. See `LICENSE` and `NOTICE`.
