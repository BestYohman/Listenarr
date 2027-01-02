# Listenarr in Rust

Listenarr as one small program. [PORTING.md](PORTING.md) says what it does and what is different, and
[WHATS-NEW.md](WHATS-NEW.md) what changed.

## Using it

Put `listenarr.exe` into the folder of the C# version, next to `config`, and start it. It is at http://localhost:4545.

```
listenarr --data "D:\Listenarr"    the folder that holds config, when it is another one
listenarr --port 4600              another port
listenarr --new                    starts with an empty library, for who had no Listenarr before
listenarr --look                   changes nothing, and runs on port 4546 beside the C# version
```

Stop the C# version first, unless you use `--look`. Two versions must never work on the same downloads and files at once.

To go back, stop it and start the C# version again. The database and the settings have the same form, which GitHub checks
with every change (`reference/back.sh`). A library folder that was added with the Rust version has to be confirmed there
once, under Settings, Root Folders. The database from before the Rust version did anything stays in
`config/database/listenarr.before-rust.db`.

It looks for new builds twice a day and installs them by itself. System, Updates turns that off.

## Working on it

```
cargo run -- --data <folder> --look
cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
```

- `src/pages` makes the pages, and the other files in `src` do the work and answer the API.
- `assets` goes into the program. `tools/icons.py` writes `src/icons.rs`.
- `tools/schema.py` writes `src/schema.sql`, the tables of a new library.
- `reference` records what the C# version answers for a made-up library (`seed.py`). GitHub runs it after a change in
  that folder, and `src/tests/mod.rs` compares. `src/tests/world.rs` is the pretend world for the other tests.
- A commit with `[release]` in its message becomes a release named `rust-<build>`, once every test has passed.
