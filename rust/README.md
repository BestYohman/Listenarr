# Listenarr in Rust

Listenarr as one small program, being written part by part. [PORTING.md](PORTING.md) says what works.

It opens the `config` folder of the C# version and only reads it, apart from who is signed in:

```
listenarr --data "C:\path\to\Listenarr" --port 4546
```

`--data` is the folder that holds `config`. The C# version can keep running on its own port.

## Working on it

```
cargo run -- --data <folder>
cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
```

- `src/pages` makes the pages, and the other files in `src` read the database and answer the API.
- `assets` goes into the program. `tools/icons.py` writes `src/icons.rs`.
- `reference` records what the C# version answers for a made-up library (`seed.py`). GitHub runs it after a change in
  that folder, and `src/tests.rs` compares.
