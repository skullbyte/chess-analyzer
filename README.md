# chess-analyzer

**English** | [Español](README.es.md)

[![ci](https://github.com/skullbyte/chess-analyzer/actions/workflows/ci.yml/badge.svg)](https://github.com/skullbyte/chess-analyzer/actions/workflows/ci.yml)

**A free, private game review for chess.**
Type your chess.com or Lichess username (or paste any game), and it tells you
which moves were brilliant, which were mistakes, and how accurately each side
played.

The desktop app runs the full Stockfish engine on your own computer, and
there is a web version for phones: no account, no uploads, no daily limit.

Open source (MIT), no minified code, tested on every change. How to check what it does: [SECURITY.md](SECURITY.md).

> The interface is in English and Spanish (switch it at the top of the page).

![chess-analyzer reviewing Morphy's Opera Game: the queen sacrifice Qb8+ is marked brilliant](docs/img/demo.gif)

## Download

**[Get the latest version](../../releases/latest)** for Windows 10/11, macOS
(Apple Silicon) or Linux. Stockfish is included: nothing else to install.

**On a phone or any browser:** open **[https://skullbyte.github.io/chess-analyzer/](https://skullbyte.github.io/chess-analyzer/)**. The
analysis runs on your device: free, unlimited and with no account, and your
games are never sent anywhere to be analysed. The internet is used to download
your games and, from Lichess's servers, the piece images and sounds. With no
connection, pasting a PGN and playing against the engine still work, with a
built-in piece set and no sounds. To keep it like an app, use your
browser's *Install app* (Android, desktop Chrome/Edge) or *Share → Add to Home
Screen* (iPhone).

<p align="center"><img src="docs/img/phone.png" width="300" alt="The web version on a phone: Morphy's Opera Game, with 16.Qb8+ marked brilliant under the board"></p>

> **The installers are not signed yet.** Signing needs a paid certificate or
> approval from a free program for open-source projects (planned), so your
> system warns you once:
>
> - **Windows:** "Windows protected your PC" → *More info* → *Run anyway*.
> - **macOS:** right-click the app → *Open*.
>
> The warning is about the missing signature, not about anything the app does.
> Every file is built by GitHub from this code, and you can check it with the
> `SHA256SUMS` files on the release page ([SECURITY.md](SECURITY.md)).

More detail below in [Getting started](#getting-started).

## Why I made this

I got tired of chess.com giving me one game review a day, and the free
reviewers out there weren't strong enough. So I built my own, as a personal
project, and used it every day for a month. Then I adapted it so anyone can
use it: it's free, it has no limit, and the whole code is here for you to read.

---

## What it does

- **Imports your games** from chess.com or Lichess by username, or from any PGN
  you paste (PGN is the standard text format for chess games).
- **Analyses every move** with Stockfish, the strongest chess engine in the
  world, running several copies at once (one per processor thread). On a
  modern computer a whole game takes seconds, not minutes. Pick *Fast*
  (depth 20), *Precise* (depth 22, the default, about what chess.com uses) or
  *Maximum* (depth 26). The same game always gets the same review.
- **Labels each move**: brilliant, great, best, excellent, good, inaccuracy,
  mistake, miss, blunder, book move or forced (see the table below).
- **Shows how well each player did**: an accuracy score from 0 to 100, an
  evaluation bar, a graph of the whole game and the best move as an arrow
  whenever you played something else. At the end, a summary with your accuracy
  in the opening, middlegame and endgame, and the key moments of the game.
- **Names the opening** you played, from the Lichess database of more than
  3,000 openings.
- **Lets you play against Stockfish** at the difficulty you choose. Each move
  gets its label a moment after it is played, and you can review the whole game
  afterwards.

## What the labels mean

| Label | Meaning |
|---|---|
| <img src="static/img/classifications/brilliant.svg" width="20" alt=""> Brilliant | The best or almost the best move, and it gives away material on purpose (at least a piece for a pawn) while keeping you at least equal. In an already won position it only counts if it is the engine's own move or forces checkmate. |
| <img src="static/img/classifications/critical.svg" width="20" alt=""> Great | The only good move. Every other move was much worse. |
| <img src="static/img/classifications/best.svg" width="20" alt=""> Best | The engine's own choice, or just as good. |
| <img src="static/img/classifications/excellent.svg" width="20" alt=""> Excellent | Almost as good as the best move. |
| <img src="static/img/classifications/okay.svg" width="20" alt=""> Good | A reasonable move that gives away a little. |
| <img src="static/img/classifications/inaccuracy.svg" width="20" alt=""> Inaccuracy | Gives away a noticeable part of your chances. |
| <img src="static/img/classifications/mistake.svg" width="20" alt=""> Mistake | Gives away a big part of your chances. |
| <img src="static/img/classifications/miss.svg" width="20" alt=""> Miss | Lets a win slip: your opponent just made a big mistake and you didn't punish it, or you had a forced mate and let it go. |
| <img src="static/img/classifications/blunder.svg" width="20" alt=""> Blunder | Throws the game away, or lets the opponent force checkmate when you could have avoided it, even in a position that was already lost (losing faster is worse). |
| <img src="static/img/classifications/theory.svg" width="20" alt=""> Book | A well-known opening move. |
| <img src="static/img/classifications/forced.svg" width="20" alt=""> Forced | The only legal move. |

## How a move is judged

Every position gets a **winning chance** between 0 and 100 %, worked out from
Stockfish's evaluation (this is the same curve Lichess uses).
A move is judged by how much of that chance it throws away:

| Chance lost | Label |
|---|---|
| none (or the engine's own move) | Best |
| less than 2 points | Excellent |
| 2 to 5 | Good |
| 5 to 10 | Inaccuracy |
| 10 to 20 | Mistake |
| 20 or more | Blunder |

These are the same limits chess.com publishes for its Game Review.

*Example:* you have a 60 % chance to win, you play a move, and now you only
have 45 %. You lost 15 points, so the move is a **mistake**.

Being up a lot changes less than you think: going from +10 to +8 still leaves
you completely winning, so it isn't punished like the same drop in an equal
position.

## Benchmarks

![Brilliant moves found: chess-analyzer 52 of 100, WintrChess 45 of 100](docs/img/bench-brilliant.svg)

![Time to review one game: chess-analyzer 7.8 s at depth 20 and 15.6 s at depth 22, WintrChess 25 s at depth 20](docs/img/bench-speed.svg)

- **Brilliant moves:** [Chessigma's benchmark](https://www.chessigma.com/benchmarks/brilliant)
  takes 100 moves that chess.com called brilliant. chess-analyzer finds 52
  at its default depth (22), WintrChess 45. (Chessigma reports 93 for its own analyzer; that number is
  theirs and closed source, so we could not check it.) It was 61 before
  v0.1.3: a sacrifice now has to hold up in Stockfish's best line, so a piece
  the opponent takes and Stockfish wins straight back counts as a trade, even
  where chess.com still calls it brilliant. On 50 public Lichess games (4,637
  moves) that removed 9 of 45 brilliant labels, mostly plain trades.
- **Famous sacrifices:** in 8 classic games (Morphy, Anderssen, Réti,
  Fischer, Kasparov…), 8 of 13 famous sacrificing moves are marked brilliant.
  The other 5 are moves Stockfish at depth 20 doesn't rate as best or
  winning, or that win material straight back.
- **Same label as chess.com:** on 717 moves from 8 real games reviewed by
  chess.com, chess-analyzer gives the same label 66 % of the time. Most
  differences are one step apart (Best vs Excellent), because two engines
  never see a position exactly alike.
- **False brilliants:** 1 in those 717 moves (measured with v0.1.2).
- **Speed:** each processor thread analyses its own position, so the whole game
  is done at once. Every review of the same game gives the same result: each
  engine searches on one thread, and a very long search stops after a fixed
  number of positions, not after a time (checked: two full benchmark runs,
  identical).

## Getting started

### Option 1: download the app (no installation of anything else)

Go to the [Releases](../../releases) page and download the file for your
system. Stockfish is already inside.

- **Windows**: `chess-analyzer_x.y.z_x64-setup.exe`. Run it to install, then open
  *chess-analyzer* from the Start menu.
- **macOS** (Apple Silicon): `chess-analyzer_x.y.z_aarch64.dmg`. Drag the app to
  *Applications*.
- **Linux**: `chess-analyzer_x.y.z_amd64.AppImage` works on any distribution:
  make it runnable (`chmod +x chess-analyzer_*.AppImage`) and open it. On
  Debian or Ubuntu you can install the `.deb` instead.

The first time, Windows and macOS warn you once because the app isn't signed
yet ([what to click](#download)). The app opens in its own window and opens no
network port.

### Option 2: build it yourself

You need [Rust](https://rustup.rs) and
[Stockfish](https://stockfishchess.org/download/) (the `stockfish` program
must be in your `PATH`, which means your terminal can run it by typing
`stockfish`).

```sh
git clone https://github.com/skullbyte/chess-analyzer
cd chess-analyzer
cargo build --release
./target/release/chess-analyzer serve
```

Then open <http://127.0.0.1:8080>.

### Terminal mode

You can also review games without the browser:

```sh
chess-analyzer chesscom <username>         # your last 5 chess.com games
chess-analyzer lichess <username>          # your last 5 Lichess games
chess-analyzer pgn my-game.pgn             # a game from a file
chess-analyzer chesscom <username> 24      # deeper: search to depth 24
```

## Settings

Pick how much of your computer the analysis may use, in the menu next to the
depth option:

| Option | Uses | Good for |
|---|---|---|
| Light | 2 processor threads, about 0.6 GB of memory | older laptops, or playing something else at the same time |
| Balanced (default) | three quarters of the threads, up to 4 GB | most computers: fast, and the computer stays smooth |
| Full power | every thread, about 0.3 GB each | the fastest review when you aren't doing anything else |

The analysis always runs at low priority, so whatever you are doing gets the
processor first.

The *Balanced* option can be changed with environment variables, set before
starting the app:

| Variable | What it does | Default |
|---|---|---|
| `ANALYSIS_THREADS` | How many processor threads Stockfish may use | three quarters of them |
| `ANALYSIS_MEMORY_MB` | Memory all the Stockfish engines may use together, in MB (each one takes about 300) | 4096 |
| `ANALYSIS_NICE` | Priority: 0 = normal, up to 19 = lowest | 10 |

For example, `ANALYSIS_THREADS=8 chess-analyzer serve`.

## Known limitations

- **Not signed yet** on Windows and macOS (see [Download](#download)).
- **The web version uses a smaller Stockfish** (Stockfish.js "lite",
  one thread per engine): weaker and slower than the desktop app's, so its
  evaluations, and sometimes its labels, can differ a little, and a review
  takes longer, above all on phones. To stay quick it reviews at depth 18
  by default (20 or 22 in ⚙, slower). The rules that turn evaluations into
  labels are the same Rust code, checked against the desktop's on every test
  game.
- **macOS: Apple Silicon only** (M1 and later). Intel Macs can
  [build it themselves](#option-2-build-it-yourself).
- **Labels are close to chess.com's, not identical:** the same label on 66 % of
  moves in our test, and most others one step apart (see [Benchmarks](#benchmarks)).
- **Loading games by username needs the internet**; analysing them doesn't.

## Privacy

- The web version (the site above) runs entirely in your browser: your games
  and their reviews never leave your device.
- The desktop app opens no network port at all. The browser version
  (`chess-analyzer serve`) only listens on your own computer (`127.0.0.1`), so
  nobody else on your network can open it.
- It only connects to the internet to download your games from the public
  chess.com and Lichess APIs, and your browser loads the pieces and sounds
  from Lichess. Nothing is uploaded anywhere.

## Credits

- [Stockfish](https://stockfishchess.org), the chess engine
  (GPL-3.0, runs as a separate program).
- [Stockfish.js](https://github.com/nmrugg/stockfish.js) by Nathan Rugg and
  Chess.com, Stockfish for the web version (GPL-3.0, downloaded when the
  site is built, licence shipped with it).
- [Lichess](https://lichess.org), for being amazing and open:
  the opening names ([lichess-org/chess-openings](https://github.com/lichess-org/chess-openings), CC0),
  the winning-chance curve and accuracy method.
- The chess pieces: loaded by your browser from Lichess, not shipped with the
  app. The default is Colin M.L. Burnett's set (GPL-2.0+); in Settings you can
  pick other free sets that Lichess hosts (Merida, Chessnut, Fantasy, Celtic,
  Spatial, Mpchess, Pixel, Shapes, Mono; authors and licences in Lichess's
  [COPYING.md](https://github.com/lichess-org/lila/blob/master/COPYING.md)). When you are offline
  the app shows [Chessnut](https://github.com/LexLuengas/chessnut-pieces) by
  Alexis Luengas instead (Apache-2.0, licence in `static/img/pieces/`).
- Built with [Rust](https://www.rust-lang.org),
  [axum](https://github.com/tokio-rs/axum) and
  [shakmaty](https://github.com/niklasf/shakmaty).

chess-analyzer is an independent project and is not affiliated with
chess.com or Lichess.

## License

[MIT](LICENSE): you can use, change, share and even sell this code, as long
as you keep the copyright notice. It comes with no warranty.
