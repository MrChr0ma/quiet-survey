# Quiet Survey

A hacking roguelike without fights or cards. You observe, deduce, and type real
commands in a simulated shell. Each run builds a new company network from a seed.

Everything is simulated: the game sends no network request and runs no command on
your computer.

## Install and run

You need stable Rust from <https://rustup.rs>.

- Windows: also install the "Desktop development with C++" workload of Visual
  Studio or its Build Tools.
- Linux: install a C compiler and the usual window libraries, for example
  `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev`.

```
cargo run --release -p gui
```

## The game

Start from your relay, enter through a public server (DMZ), move to the internal
network, and read `/root/flag.txt` on the last server. A run ends for good when:

- detection reaches 100%: the SOC cuts your access;
- the 150 minutes are over: the day team arrives.

Noise costs detection, silence costs time, reading files is free. Repeating a
technique makes it louder. At 40% the SOC listens more closely. At 70% it closes
your sessions, and time itself gives you away. Once root on a machine, you can erase
its logs to lower detection, and you choose one module out of three.

The last server wants an SSH key and its passphrase, which are on two different
machines. One internal machine is a trap: compare its banners before you touch it.

### Commands

| Command | Effect |
| --- | --- |
| `nmap 10.0.0.0/24`, `nmap -T1 10.0.0.5` | find machines, scan one (`-T1` is slow and quiet) |
| `curl "http://10.0.0.5/page?x=1"` | open a web page, with your own payload in the address |
| `ssh USER@ADDRESS`, `ssh -i KEY USER@ADDRESS` | log in with a password or a key |
| `crack HASH` or `crack FILE` | try a word list on MD5 hashes |
| `ls -la`, `cd`, `pwd`, `cat`, `strings`, `grep`, `find` | look around |
| `id`, `whoami`, `hostname`, `ip a` | know where you are |
| `echo`, `cp`, `rm`, `mkdir`, `chmod`, `export` | change things |
| `sudo -l`, `sudo COMMAND`, `su` | become somebody else |
| `wait MINUTES` | let scheduled tasks run |
| `hint` | a lead, then a clearer one, for some time |
| `help`, `help NAME`, `history`, `clear`, `exit` | the rest |

The shell understands `>`, `>>`, `2>`, `|`, `;`, `&&`, `||`, `$NAME`, `$(command)` and
quotes.

### Keys

| Key | Effect |
| --- | --- |
| Tab | complete a command, a path or an address |
| Up, Down | walk through the history |
| Page Up, Page Down | scroll the shell |
| Ctrl+C | copy the selection, or drop the current line |
| Ctrl+L | clear the screen |
| F2, F3 | choose in the map or the notebook with the arrows, Enter inserts |
| Esc | back to the shell |
| Ctrl + and Ctrl - | text size |
| F4 | animations on or off |
| F10 twice | leave the run |

## Web version

```
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
cd crates/gui
trunk serve --release
```

Then open <http://127.0.0.1:8080>. `trunk build --release` writes the site in
`dist/`, which any static web server can host. It needs a browser with WebGPU or
WebGL 2.

## Code

- `crates/engine`: the simulation, without any graphics. The interface calls
  `Game::submit` with a typed line and draws the state it reads back.
- `crates/gui`: the interface. It holds no rule of the game.
- `crates/solver`: a player that only types commands and reads the screen.

All balancing values are in `crates/engine/balance.toml`.

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --release -p solver              # plays 500 seeds
cargo run --release -p solver -- 7F3A-19C2 # shows one run line by line
```

The interface tests save a picture of each screen in `target/screens`.

## Add a flaw

A flaw is never a scripted puzzle. It is a state of the machine that the commands
make useful. The compiler guides you: every `match` is exhaustive, so a new enum
value shows each place to complete.

A new way to root:

1. In `crates/engine/src/generate.rs`, add a value to `RootPath` and to the `roots`
   list. With more than four values, only the first four of the shuffled list are used.
2. Write a function next to `cron_script` that installs the files, permissions and
   note of the flaw, and returns the sentence for the final report. Call it in `server`.
3. Add its two hints in `hint_text`, in `help.rs`.
4. If no command can use this state yet, add the behaviour to the command itself
   (`commands.rs`, `shell.rs` or `cron.rs`), never a check for your flaw.
5. Add solutions to `every_way_to_root_accepts_several_solutions` in `tests.rs`, and
   teach the solver in `become_root`. `cargo test` then plays 500 seeds with it.

A new web flaw follows the same path, with `WebFlaw` in `generate.rs`, a site in
`sites.rs`, and a `Handler` in `web.rs` that says what the page does with its
parameter.

## Credits

See [CREDITS.md](CREDITS.md) for the fonts. Ideas for later are in
[IDEAS.md](IDEAS.md).
