# Quiet Survey

A hacking roguelike without fights or cards. You observe, deduce, and type real
commands in a simulated shell. Everything is simulated: the game sends no network
request and runs no command on your computer.

**Status: playable slice.** One machine, one web flaw (file inclusion), one way to
root (SUID tool open to PATH hijacking).

## Run

You need stable Rust from <https://rustup.rs>. On Windows, also install the
"Desktop development with C++" workload of Visual Studio.

```
cargo run --release -p gui
```

## Play

Read `/root/flag.txt` on the target before you run out of time (150 minutes) and
before detection reaches 100%. Noisy commands cost detection, quiet ones cost
time, reading files is free.

Type `help` for the commands, `help NAME` for examples, `hint` if you are stuck.

| Key | Effect |
| --- | --- |
| Tab | complete a command, a path or an address |
| Up, Down | walk through the history |
| Ctrl+C | copy the selection, or drop the current line |
| F2, F3 | choose in the map or the notebook with the arrows, Enter inserts |
| Esc | back to the shell |
| Ctrl + and Ctrl - | text size |
| F4 | animations on or off |
| F10 twice | leave the run |

## Code

- `crates/engine`: the simulation, without any graphics. All balancing values are
  in `crates/engine/balance.toml`.
- `crates/gui`: the interface. It sends typed lines and draws the state.

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The interface tests save a picture of each screen in `target/screens`.
