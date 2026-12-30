//! The native CLI and OpenKumite's WASI builder share one conversion.
mod portrait;

use anyhow::{Context, Result, ensure};
use ok_converter_common::psx::{Pcm, flac};
use ok_converter_common::{disc::Disc, io::Vfs};
use ok_garouden_converter::{Garouden as Files, audio, scenes, tables};
use ok_pak_common::builder::{Game, Input, InputKind, Job, Out, Pak, PakBuilder, Part, Renamed, Sources};
use serde_json::{Value, json};

const LOGIC: &[u8] = include_bytes!("../logic/garouden.wasm");
const MUSIC: &str = "music";
pub const FIGHTERS: usize = 41;
pub const ARENAS: usize = 25;

pub const GAME: Game = Game {
    id: "garouden",
    name: "Garouden Breakblow: Fist or Twist",
    version: env!("CARGO_PKG_VERSION"),
    data: 1,
    stage: Some("ALPHA"),
    inputs: &[Input {
        id: "garouden",
        name: "Garouden Breakblow: Fist or Twist",
        about: "PlayStation 2, Japan (SLPS-25747). One to four players, online play, survival, training and motion gallery.",
        choose: "Choose a CHD or ISO, or a ZIP or 7z of the disc.",
        required: true,
        kind: InputKind::Image,
        types: &[],
        bytes: 1_260_000_000,
        optional: &[Part { id: MUSIC, name: "Music", bytes: 420_000_000 }],
    }],
};

/// The menu pictures, by the resource numbers of the disc.
const PICTURES: std::ops::Range<usize> = 5429..5947;
/// The scenes: the fight's display, the lists, the title, and the choices of fighters and arena.
const SCREENS: [u32; 5] = [5225, 5306, 5320, 5390, 5589];

/// Those that this builder draws.
const PORTRAITS: &str = "images/portraits/";

/// What the game reads of the converter's files, under the same names.
fn wanted(path: &str) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let id = name.split('_').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let keep = match path.split('/').next()? {
        "images" if path.starts_with(PORTRAITS) => true,
        "images" => matches!(id, 5429..=5504 | 5511..=5586 | 5612..=5634 | 5938..=5941 | 5944..=5946),
        "models" if path.starts_with("models/other/") => SCREENS.contains(&id),
        "sfx" => path.starts_with("sfx/effects/"),
        // (Cross-fight plays the tables of the hit and the guard; the game itself draws two of the pictures)
        "vfx" => matches!(
            name,
            "effects.json" | "HIT_S_t01.png" | "HIT_S_t02.png" | "HIT_S_t03.png" | "ase_05_fr4.png" | "GUARD_B_t01.png"
        ),
        _ => true,
    };
    keep.then(|| path.to_owned())
}

/// The songs the game plays: the title, the menus and one for each arena.
fn played(song: &str) -> bool {
    song.get(1..3)
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| matches!(n, 1 | 2 | 5..=19 | 21..=23 | 25..=28 | 30 | 31))
}

pub struct Garouden;

impl PakBuilder for Garouden {
    fn games(&self) -> &'static [Game] {
        &[GAME]
    }
    fn logic(&self) -> &'static [u8] {
        LOGIC
    }
    fn build(&self, game: &str, from: &Sources, job: &Job, out: &mut dyn Out) -> Result<()> {
        ensure!(game == GAME.id, "no game {game}");
        job.go()?;
        let image = job.disc(from, game)?;
        let music = !from.get(game).is_some_and(|s| s.skip.iter().any(|p| p == MUSIC));
        let work = job.folder(game);
        convert(&image, job, &work, &|path| music || !path.starts_with("music/"))?;
        (job.log)("[garouden] Writing the pak");
        let pak = Pak::new(&GAME, LOGIC, job, out)?;
        pak.take(&work)?;
        pak.finish()
    }
}

/// Everything of the disc the game reads, into `made`, which reads back what it has. Another pak that has these fighters
/// keeps only what it wants, and is asked for `music/` before the songs.
pub fn convert(image: &Disc, job: &Job, made: &dyn Vfs, keep: &(dyn Fn(&str) -> bool + Sync)) -> Result<()> {
    let Files { res, streams, .. } = Files::open(image)?;
    let name = |path: &str| wanted(path).filter(|name| keep(name));
    let files = Renamed { to: made, name: &name };
    let step = |text: &str| {
        (job.log)(&format!("[garouden] {text}"));
        job.go()
    };
    step("Fighters")?;
    let names = tables::fighter_names(&res, &audio::stream_names(&streams.get(0)));
    let fighters = scenes::fighters(&res, &files, &names)?;
    ensure!(fighters.len() == FIGHTERS, "Incomplete fighters");
    step("Arenas")?;
    let arenas = scenes::arenas(&res, &files)?;
    ensure!(arenas.as_array().is_some_and(|a| a.len() == ARENAS), "Incomplete arenas");
    step("Pictures")?;
    let images = scenes::images(&res, &files, PICTURES)?;
    let screens = scenes::others(&res, &files)?;
    let screens: Vec<&str> =
        screens.iter().filter_map(|s| s["file"].as_str()).filter(|f| wanted(f).is_some()).collect();
    ensure!(screens.len() == SCREENS.len(), "Incomplete menus");
    tables::effects(&res, &files)?;
    step("Sound")?;
    audio::banks(&res, &files)?;
    let mut songs = vec![];
    if keep("music/") {
        step("Music")?;
        let song = |name: &str, pcm: &[Vec<i16>]| {
            job.go()?;
            let file = format!("music/{name}.flac");
            if played(name) && keep(&file) {
                let [left, right] = pcm else { anyhow::bail!("{name} is not stereo") };
                let samples = left.iter().zip(right).flat_map(|(l, r)| [*l, *r]).collect();
                files.write(&file, &flac(&Pcm { rate: audio::RATE, channels: 2, samples })?)?;
            }
            Ok(file)
        };
        let list = audio::streams(&streams, &files, &song)?.0;
        songs = list.as_array().context("no music")?.iter().map(|m| m["file"].clone()).collect();
        songs.retain(|f| f.as_str().and_then(|f| f.strip_prefix("music/").filter(|_| keep(f))).is_some_and(played));
    }
    let pictures: Vec<&Value> = images.as_array().context("no pictures")?.iter().map(|i| &i["file"]).collect();
    let pictures: Vec<_> = pictures.into_iter().filter(|f| f.as_str().and_then(name).is_some()).collect();
    step("Portraits")?;
    let mut pictures: Vec<Value> = pictures.into_iter().cloned().collect();
    for f in fighters.iter().filter_map(Value::as_object) {
        let text = |key: &str| f.get(key).and_then(Value::as_str).context("broken fighter");
        let who = text("id")?.trim_start_matches('c');
        if pictures.iter().filter_map(Value::as_str).any(|p| p.contains(&format!("_Lp1_{who}_"))) {
            continue;
        }
        job.go()?;
        let costumes = f.get("costumes").and_then(Value::as_array).context("no costumes")?;
        let costumes: Vec<&str> = costumes.iter().filter_map(Value::as_str).collect();
        for (costume, png) in costumes.iter().zip(portrait::draw(&made.read(text("file")?)?, &costumes)?) {
            // "costume 1 2P"
            let [_, number, player] = costume.split(' ').collect::<Vec<_>>()[..] else {
                anyhow::bail!("an unknown costume {costume}")
            };
            let file = format!("{PORTRAITS}own_Lp{}_{who}_{number}.png", player.trim_end_matches('P'));
            files.write(&file, &png)?;
            pictures.push(file.into());
        }
    }
    let index = json!({"format": 3, "fighters": fighters, "arenas": arenas, "pictures": pictures, "screens": screens, "music": songs});
    files.write("index.json", index.to_string().as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_game_reads_is_kept() {
        for path in [
            "models/fighters/c01_tan.glb",
            "sfx/effects/common_045.wav",
            "images/x/5429_Lp1_01_1.png",
            "models/other/5320_base.glb",
            "images/portraits/own_Lp1_14_1.png",
        ] {
            assert_eq!(wanted(path).as_deref(), Some(path));
        }
        for path in
            ["sfx/voices/sys_str_01.wav", "images/x/5505_y.png", "models/other/6376_tom_bg01.glb", "vfx/blood_spot.png"]
        {
            assert_eq!(wanted(path), None, "{path}");
        }
        assert!(played("m01_title") && played("m26_pre_temp.flac") && !played("m41_ending"));
    }
}
