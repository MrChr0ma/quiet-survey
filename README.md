# Quiet Survey

A hacking roguelike without fights or cards. You observe, deduce, and type real
commands in a simulated shell. Each run builds a new company network from a seed.

![The game: map, shell and notebook](docs/images/game.png)

Everything is simulated: the game sends no network request and runs no command on
your computer. The companies, people and passwords are invented.

## Download

On Windows, get `QuietSurvey.exe` from the
[latest release](https://github.com/MrChr0ma/quiet-survey/releases/latest) and
double-click it. There is nothing to install. The file is not signed, so Windows may
show a warning.

## Build and run

You need stable Rust from <https://rustup.rs>.

- Windows: also install the "Desktop development with C++" workload of Visual
  Studio or its Build Tools.
- Linux: install a C compiler and the usual window libraries, for example
  `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev`.

From the project folder:

```
cargo run --release -p gui
```

The program is then also in `target/release` (`gui.exe` on Windows).

## The game

Start from your relay with a single lead, find a public server (DMZ), move to the
internal network, and read `/root/flag.txt` on the last server. A run ends for good when:

- detection reaches 100%: the SOC cuts your access;
- the 150 minutes are over: the day team arrives.

Noise costs detection, silence costs time, reading files is free. Repeating a
technique makes it louder. At 40% the SOC listens more closely. At 70% it closes
your sessions, and time itself gives you away. Once root on a machine, you can erase
its logs to lower detection, and you choose one module out of three.

The last server wants an SSH key and its passphrase, which are on two different
machines. One internal machine is a trap: compare its banners before you touch it.

The goal stays at the top of the notebook, on the right.

![Choosing one module out of three](docs/images/modules.png)

### Seeds

**New run** draws a random seed, so a new network: the way the run starts, addresses,
names, passwords, flaws and the place of the trap change. The seed is shown at the top left, for example
`7F3A-19C2`. Type it on the title screen to play the same network again, or give it to
a friend.

### First steps

1. Nobody gives you the address of the target. Read what you have: `ls lead`, then
   `cat lead/note.txt`. The seed chooses one start out of six, and each one leads to
   the address and the web port of a public server.
2. Scan it with `nmap ADDRESS`, then open its site: `curl http://ADDRESS:PORT/`. Look
   for a link with a parameter, and for a sentence that gives away how the site works.
3. Send something unexpected in that parameter, find a user name and a password, then
   log in with `ssh USER@ADDRESS`.
4. Look for a way to root: read the notes, then try `sudo -l`, `cat /etc/crontab` and
   `ls -l /var/backups`. `find / -perm -4000` helps too, but costs some time and noise.
5. As root, choose a module, erase `/var/log/auth.log`, read `/root`, then use `ip a` to
   see which network comes next.

Stuck? `hint` gives a lead for a few minutes of game time. The final report shows your
path, your costly moves and what there was to find.

![The final report](docs/images/report.png)

### The six starts

This table spoils the first minutes of a run.

| Start | In `lead` | What the seed changes | Difficulty |
| --- | --- | --- | --- |
| Network capture | a `.pcap` file | protocol (HTTP, DNS or SMTP), names, other traffic | easy |
| Hidden clue in a file | a picture, a PDF or a mail | the hiding place, the address it reveals | easy |
| Name server | the address of a DNS server | the zone, the record that holds the clue | medium |
| Decoys | a range full of traps | the real machine, and what gives it away | medium |
| Forgotten box | the address of a small machine | its weakness, its account, the second network | medium |
| Port knocking | a script with a missing number, a log | the sequence, the missing port | hard |

`hint` knows each start: a direction first, then the commands to type. The final report
names the start and its difficulty.

### Commands

| Command                                                 | Effect                                                |
| ------------------------------------------------------- | ----------------------------------------------------- |
| `nmap 10.0.0.0/24`, `nmap -T1 10.0.0.5`                 | find machines, scan one (`-T1` is slow and quiet)     |
| `curl "http://10.0.0.5/page?x=1"`                       | open a web page, with your own payload in the address |
| `ssh USER@ADDRESS`, `ssh -i KEY USER@ADDRESS`           | log in with a password or a key                       |
| `tcpdump -A -r FILE`                                    | read a network capture                                |
| `dig @SERVER NAME TYPE`                                 | question a name server (`ANY`, `AXFR`...)             |
| `ssh-keyscan ADDRESS`                                   | compare the keys and versions of ssh servers          |
| `knock HOST PORT PORT`                                  | hit ports in a given order                            |
| `exiftool FILE`, `base64 -d`                            | look for what a file hides                            |
| `crack HASH` or `crack FILE`                            | try a word list on MD5 hashes                         |
| `ls -la`, `cd`, `pwd`, `cat`, `strings`, `grep`, `find` | look around                                           |
| `id`, `whoami`, `hostname`, `ip a`                      | know where you are                                    |
| `echo`, `cp`, `rm`, `mkdir`, `chmod`, `export`          | change things                                         |
| `sudo -l`, `sudo COMMAND`, `su`                         | become somebody else                                  |
| `wait MINUTES`                                          | let scheduled tasks run                               |
| `hint`                                                  | a lead, then a clearer one, for some time             |
| `help`, `help NAME`, `history`, `clear`, `exit`         | the rest                                              |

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

The same checks run on GitHub for Windows, Linux and the web build, see
`.github/workflows/ci.yml`. The interface tests save a picture of each screen in `target/screens`.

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

## Add a start

Starts live in `crates/engine/src/start.rs`. They all end the same way: the player knows
the address and the web port of one public server.

- They draw from their own stream (`GameRng::for_start`), so they never change the rest
  of a seed. `the_start_leaves_the_rest_of_the_lab_alone` checks it.
- The same seed and the same `START_VERSION` give the same start. Adding a kind, or
  changing what an existing one draws, changes old seeds: raise `START_VERSION`, then
  write down the new value in `a_version_of_the_starts_never_changes`.
- The briefing, the goal and the map stay the same for every kind.

To add one:

1. Add a value to `StartKind` and to `StartKind::ALL`, with a name and a difficulty.
2. Write a method next to `capture` that puts files in `lead` and machines in the world,
   and returns two hints and the sentence for the final report. The clue must follow from
   a command, never from a guess.
3. If the start has two steps, complete `start_stage` in `help.rs` and `next_hints`.
4. Teach the solver in `crates/solver/src/way_in.rs`. `cargo test` then solves 100 seeds
   of each kind, and compares the address and the port with the real ones.

## Credits

See [CREDITS.md](CREDITS.md) for the fonts. Ideas for later are in
[IDEAS.md](IDEAS.md).

## License

All rights reserved, see [LICENSE](LICENSE). If you want to use something from this
project, ask first by opening an issue. The fonts keep their own free license.
