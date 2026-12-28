# Garouden Breakblow for OpenKumite (alpha)

Play **Garouden Breakblow: Fist or Twist** in [OpenKumite](https://github.com/openkumite/openkumite) with your own disc
(PlayStation 2, Japan, SLPS-25747). This is a pak builder: a plugin that OpenKumite downloads apart from the engine. It
makes the game's pak on your device and contains no game data. Keep the pak for your own use.

The [converter](https://github.com/openkumite/ok_garouden_converter) supplies the models, motions, pictures and sound.
The game runs as a Rust WebAssembly module inside OpenKumite, without a BIOS or an emulator.

## Build and play

Download `garouden.builder` from the [releases](https://github.com/openkumite/ok_garouden_pak_builder/releases). In
OpenKumite open **Game data → Pak builders**, add it from the file, then choose your disc: a CHD or ISO, or a ZIP or 7z
of one. The pak is about 1.26 GB, or 840 MB without the music, and takes some six minutes to make in
OpenKumite.

From source, with stable Rust and `sh`:

```sh
rustup target add wasm32-wasip1
mkdir -p out
cargo run --locked --release -- garouden out/garouden.pak --garouden "/path/to/Garouden Breakblow.chd"
openkumite out/garouden.pak
```

Add `--without garouden/music` to leave the music out.

## The game

All 41 fighters in every costume and all 25 arenas, in five modes: **VS CPU**, **VS PLAYER** on one computer,
**PRACTICE** (the other fighter stands still and recovers), **WATCH** (the computer against itself) and **MOTION GALLERY**.
A match is the first to two rounds of 60 seconds.

| Action | Solo keyboard | Pad |
| --- | --- | --- |
| Left punch, right punch | U, I | 1, 2 |
| Left kick, right kick | J, K | 3, 4 |
| Another strike | Forward or Down with a button | the same |
| Throw, or break a throw | U + I | 1 + 2 |
| Guard high and middle | hold Back | the same |
| Guard middle and low | hold Down + Back | the same |
| Sidestep | Up, Down | the same |
| Pause, with this list | Enter | Start |

Forward is towards the opponent. When a strike lands or is guarded, press the next one: up to three, and the third hit
knocks down. In VS PLAYER on one keyboard, the first player has WASD with F, G, V and B, the second the arrows with
`;`, `'`, `.` and `/`.

## What the alpha covers

Every motion is the disc's: strikes, throws with both fighters' halves, guards, reactions, falls, walk-ons and win poses.
The original move lists, damage and computer play are not decoded, so the rules are this pak's own:

- A strike's button, height, reach and moment of contact are measured on its motion. Damage follows from its speed.
- Each fighter has twelve strikes and up to three throws, not the whole move list. Grapplers with few strikes have some on
  two buttons.
- Which sound goes with what is a guess from the sounds' shape, as are the arenas' names and songs.
- The walls are the disc's, but for two arenas without collision files.

Missing: story, survival and character making, ground fighting, special states, breakable objects and moving arenas,
cloth, faces and hand poses, movies, voices of the story, settings, saves and online play.

## Development

- `src/` is the builder, as a command line and as OpenKumite's module.
- `game/src/`: `model.rs` reads the GLBs, `moves.rs` finds and measures a fighter's motions, `fight.rs` has the rules,
  `cpu.rs` the computer's pad, `view.rs` the camera, `ui.rs` the screens.
- `sh check.sh` runs formatting, Clippy and the tests. These variables add a build with and without music, every fighter,
  costume and clip, a match in every arena, and pictures from the engine:

```sh
GAROUDEN_DISC="/path/to/Garouden Breakblow.chd" OK_GAROUDEN_PAK="$PWD/out/garouden.pak" \
OPENKUMITE="/path/to/openkumite" sh check.sh
```

- `CARGO_ARGS=--locked sh ../ok_pak_common/build_module.sh . out` makes `out/garouden.builder`, with
  [ok_pak_common](https://github.com/openkumite/ok_pak_common) beside this folder. A tag `vX.Y.Z` releases it.

[MIT](LICENSE). Based on the [Zero Divide builder](https://github.com/openkumite/ok_zero_divide_pak_builder). Unofficial,
not affiliated with the makers or publishers of Garouden Breakblow. It belongs to its owners.
