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

All 41 fighters in every costume and 24 arenas, behind the disc's own title, menus, choices of fighter and arena, and
fight display:

- **Versus**: against the **CPU**, **2P** on one computer, **CPU VS CPU**, or **WATCH** any two fighters.
- **2 VS 2** and **FREE FOR ALL**: four fighters at once. Left / Right sets how many of them are people, 1 to 4; the
  computer plays the others. Without a pad for each, the first two share the keyboard.
- **Online**: 1 VS 1, 2 VS 2 or FREE FOR ALL for two to four computers.
- **Survival**: one opponent after another. A win gives back a part of the health.
- **Training**: the other fighter stands still and recovers.
- **Profile**: every motion of a fighter.
- **Options**: rounds to win, round time and CPU level. They are kept; online matches use the first settings.

Every fighter and costume is open from the start. On the choice of fighters, Left / Right goes on to a second page with
those the disc keeps for its story or never shows; the builder draws portraits of the twelve it has none of.

| Action | Solo keyboard | Pad |
| --- | --- | --- |
| Left punch, right punch | U, I | 1, 2 |
| Left kick, right kick | J, K | 3, 4 |
| Another strike | Forward or Down with a button | the same |
| Throw, or break a throw | U + I | 1 + 2 |
| Secret technique, for one level | J + K | 3 + 4 |
| Guard high and middle | hold Back | the same |
| Guard middle and low | hold Down + Back | the same |
| Sidestep | Up, Down | the same |
| Pause, with this list | Enter | Start |

Forward is towards the opponent. When a strike lands or is guarded, press the next one: up to three, and the third hit
knocks down. Strikes given and taken fill the gauge of the secret technique, which has three levels. The figures beside
the names show where a fighter is hurt. With two players on one keyboard, the first player has WASD with F, G, V and B,
the second the arrows with `;`, `'`, `.` and `/`.

## Online

The players meet through a [matchbox](https://github.com/johanhelsing/matchbox) server, which one of you runs:

```sh
cargo install matchbox_server
matchbox_server 0.0.0.0:3536
```

In **Versus → ONLINE** everyone enters the same server address (`ws://HOST:3536`), code and number of players. One creates
the room and the others join. Everyone chooses their own fighter, and the first player the arena and those of the computer. All need
the same pak and OpenKumite version. There is no STUN or TURN server, so the players must reach each other directly, as on
one local network or a VPN.

## What the alpha covers

Every motion is the disc's: strikes, throws with both fighters' halves, guards, reactions, falls, walk-ons and win poses.
The original move lists, damage and computer play are not decoded, so the rules are this pak's own:

- A strike's button, height, reach and moment of contact are measured on its motion. Damage follows from its speed.
- Each fighter has twelve strikes and up to three throws, not the whole move list. Grapplers with few strikes have some on
  two buttons.
- The secret technique is a fighter's strongest strike with double damage. What fills its gauge is this pak's own rule.
- Four fighters at once and online play are additions: the original has neither.
- Heads turn to the opponent as far as a neck goes, on top of the motions.
- Bodies keep apart by the shape of trunk, arms and legs, measured on each fighter's model. Fists and the kicking leg may
  go a little into whom they hit.
- Which sound goes with what is a guess from the sounds' shape, as are the arenas' names and songs.
- The walls are the disc's, but for the cherry trees, which have no collision file. An unfinished copy of the dojo that
  the disc's own game does not use is left out.
- Breakable things stand whole. What is between the camera and the fighters is not drawn.

Missing: story, tournaments and character making, ground fighting, special states, breakable objects and moving arenas,
cloth, faces and hand poses, movies, and voices of the story.

## Development

- `src/` is the builder, as a command line and as OpenKumite's module. `portrait.rs` draws the missing portraits.
- `game/src/`: `model.rs` reads the GLBs, `moves.rs` finds and measures a fighter's motions, `fight.rs` has the rules,
  `cpu.rs` the computer's pad, `view.rs` the camera, `screen.rs` draws the disc's menu scenes, `ui.rs` puts the game's
  state in them, and `online.rs` has the rooms.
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
