//! Garouden Breakblow for OpenKumite: local fights with the player's own converted disc.
mod cpu;
mod fight;
mod model;
mod moves;
mod ui;
mod view;

use anyhow::{Context, Result, ensure};
use cpu::Cpu;
use fight::{Event, Fight};
use kumite_sdk::{self as sdk, Game, Input, Key, MusicFile, SoundFile, button};
use moves::Kit;
use serde::Deserialize;

const MODES: [&str; 5] = ["VS CPU", "VS PLAYER", "PRACTICE", "WATCH", "MOTION GALLERY"];
const PLAYER: usize = 1;
const PRACTICE: usize = 2;
const WATCH: usize = 3;
const GALLERY: usize = 4;
const PAUSE: [&str; 3] = ["RESUME", "SELECT FIGHTERS", "TITLE"];

#[derive(Deserialize)]
struct Index {
    format: u32,
    fighters: Vec<Fighter>,
    arenas: Vec<Arena>,
    pictures: Vec<String>,
    music: Vec<String>,
}
#[derive(Deserialize)]
struct Fighter {
    id: String,
    file: String,
    costumes: Vec<String>,
}
#[derive(Deserialize)]
struct Arena {
    id: String,
    file: String,
    walls: Vec<Vec<[f32; 2]>>,
}

fn read(file: &str) -> Result<Vec<u8>> {
    sdk::file(&format!("assets/{file}")).with_context(|| format!("the pak has no {file}"))
}
fn png(bytes: &[u8]) -> Result<image::RgbaImage> {
    Ok(image::load_from_memory_with_format(bytes, image::ImageFormat::Png)?.into_rgba8())
}
fn cycle(i: usize, by: isize, count: usize) -> usize {
    (i as isize + by).rem_euclid(count.max(1) as isize) as usize
}

fn square(x: f32, z: f32) -> Vec<[f32; 2]> {
    vec![[-x, -z], [-x, z], [x, z], [x, -z]]
}

impl Fighter {
    /// As the game's menus write it, which have no names for the last four.
    fn name(&self) -> &'static str {
        match self.id.as_str() {
            "c01" => "BUNSHICHI TANBA",
            "c02" => "RYOJI KUBO",
            "c03" => "SHOZAN MATSUO",
            "c04" => "TSUTOMU HIMEKAWA",
            "c05" => "JYOHEI TSUTSUMI",
            "c06" => "GREAT TATSUMI",
            "c07" => "HIKOICHI KURAMA",
            "c08" => "HIROSHI NAGATA",
            "c09" => "TOSHIO KAJIWARA",
            "c10" => "SOICHIRO IZUMI",
            "c11" => "JYUZO FUJIMAKI",
            "c12" => "JYUMEI KUGA",
            "c13" => "\"CRYBABY\" SAKURA",
            "c14" => "KENGO TOMITA",
            "c15" => "ROGUE",
            "c16" => "JIU-JITSU-KA",
            "c17" => "NYOSUI TATEWAKI",
            "c18" => "KENSUKE KUDOU",
            "c20" => "KYOICHI KIMIKAWA",
            "c21" => "TERUO KATAOKA",
            "c22" => "TORU KAMIYAMA",
            "c23" => "KOJI KAZAMA",
            "c24" => "KOZO HATANAKA",
            "c25" => "CHUCK LUIS",
            "c26" => "KENJI YASUHARA",
            "c27" => "KOSEI INO",
            "c28" => "YUMIHIKO FUNAMURA",
            "c29" => "YUKIO NISHINA",
            "c30" => "KAZUE SHIINA",
            "c70" => "YA-KU-ZA",
            "c71" => "CHIN-PI-RA",
            "c72" => "JUDO-KA",
            "c73" => "BUNKERD",
            "c74" => "KENPO-KA",
            "c82" => "YUJIRO HAMMA",
            "c83" => "JYOJI UMEKAWA",
            "c84" => "RIKIOZAN",
            "c90" => "TANBA (ANOTHER)",
            "c91" => "UMEKAWA (ANOTHER 1)",
            "c92" => "UMEKAWA (ANOTHER 2)",
            "c93" => "UMEKAWA (ANOTHER 3)",
            _ => "?",
        }
    }
}

impl Arena {
    fn number(&self) -> u32 {
        self.id.trim_start_matches("ring").parse().unwrap_or(0)
    }
    /// What it shows, and its song's number. The songs are named after their places.
    fn about(&self) -> (&'static str, u32) {
        match self.number() {
            0 => ("LOCKER ROOM", 27),
            1 => ("TOURNAMENT HALL", 5),
            2 => ("FAW RING", 6),
            3 => ("WRESTLING GYM", 8),
            4 => ("DOJO", 9),
            5 => ("BACK ALLEY", 10),
            6 => ("PRAIRIE", 11),
            7 => ("PARK", 12),
            8 => ("GREAT'S OFFICE", 13),
            9 => ("GARDEN", 14),
            10 => ("ARENA RING", 7),
            11 => ("WAREHOUSE GYM", 16),
            12 => ("BUILDING SITE", 17),
            13 => ("CHERRY TREES", 18),
            14 => ("DOJO WITH A TABLE", 9),
            15 => ("WAITING ROOM", 21),
            16 => ("NIGHT TOWN", 22),
            17 => ("CEMETERY", 23),
            18 => ("MATSUO'S OFFICE", 25),
            19 => ("TEMPLE", 26),
            22 => ("SUBWAY", 28),
            26 => ("OLD TOWN", 19),
            27 => ("BRAZILIAN GYM", 15),
            29 => ("BACKSTREET", 30),
            _ => ("CHINESE ALLEY", 31),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Pick {
    id: usize,
    costume: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Title,
    Select,
    Arena,
    /// Shown for a picture before the models are read.
    Loading,
    Battle,
    Gallery,
}

struct Garouden {
    index: Index,
    view: view::View,
    page: Page,
    clock: u32,
    mode: usize,
    picks: [Pick; 2],
    locked: [bool; 2],
    arena: usize,
    /// The portraits and the arena's photo in the engine's textures.
    shown: [Option<String>; 3],
    fight: Option<Fight>,
    cpu: [Cpu; 2],
    paused: Option<usize>,
    clip: usize,
    still: bool,
    yaw: f32,
    far: f32,
    song: Option<String>,
}

impl Garouden {
    fn open() -> Result<Self> {
        let mut index: Index = serde_json::from_slice(&read("index.json")?)?;
        ensure!(index.format == 1 && index.fighters.len() > 1 && !index.arenas.is_empty(), "build this pak again");
        // Two arenas have no collision files. One is the dojo again, with a table.
        let dojo = index.arenas.iter().find(|a| a.id == "ring04").map(|a| a.walls.clone()).unwrap_or_default();
        for a in index.arenas.iter_mut().filter(|a| a.walls.is_empty()) {
            if a.id == "ring14" {
                a.walls = dojo.clone();
                a.walls.push(square(0.96, 1.18));
            } else {
                a.walls = vec![square(6., 6.)]; // shortcut: a guess, until the edge of the cherry trees is known
            }
        }
        let mut g = Self {
            index,
            view: view::View::open()?,
            page: Page::Title,
            clock: 0,
            mode: 0,
            picks: [Pick::default(), Pick { id: 3, costume: 0 }],
            locked: [false; 2],
            arena: 1,
            shown: [const { None }; 3],
            fight: None,
            cpu: [Cpu::new(7), Cpu::new(40503)],
            paused: None,
            clip: 0,
            still: false,
            yaw: 1.,
            far: 4.,
            song: None,
        };
        for (texture, name) in [(ui::LOGO, "_titlenew"), (ui::FIRE, "_title_bg"), (ui::WORDS, "_bat_text2")] {
            g.picture(texture, name)?;
        }
        sdk::touch_menu(true);
        g.music();
        Ok(g)
    }
    fn picture(&self, texture: u32, name: &str) -> Result<()> {
        let end = format!("{name}.png");
        let file =
            self.index.pictures.iter().find(|p| p.ends_with(&end)).with_context(|| format!("no picture {name}"))?;
        let png = png(&read(file)?)?;
        ensure!(sdk::texture(texture, [png.width(), png.height()], true, &png), "{file} refused");
        Ok(())
    }
    fn fighter(&self, side: usize) -> &Fighter {
        &self.index.fighters[self.picks[side].id]
    }
    /// The disc's portrait of this pick, or of the fighter in other clothes. Some have none.
    fn portrait(&self, side: usize) -> Option<String> {
        let f = self.fighter(side);
        let label = f.costumes.get(self.picks[side].costume)?;
        let mut words = label.split(' ').skip(1);
        let (number, player) = (words.next()?, words.next()?.get(..1)?);
        let who = f.id.trim_start_matches('c');
        let tries = [format!("_Lp{player}_{who}_{number}"), format!("_Lp1_{who}_{number}")];
        let has = |n: &String| self.index.pictures.iter().any(|p| p.ends_with(&format!("{n}.png")));
        tries.into_iter().find(has).or_else(|| (0..5).map(|n| format!("_Lp1_{who}_{n}")).find(has))
    }
    /// Keeps the menu's pictures on the current picks.
    fn pictures(&mut self) -> Result<()> {
        let photo = format!("_ss_ring{:02}", self.index.arenas[self.arena].number());
        let photo = self.index.pictures.iter().any(|p| p.ends_with(&format!("{photo}.png"))).then_some(photo);
        for (i, want) in [self.portrait(0), self.portrait(1), photo].into_iter().enumerate() {
            if self.shown[i] != want {
                if let Some(name) = &want {
                    self.picture(ui::PICKS + i as u32, name)?;
                }
                self.shown[i] = want;
            }
        }
        Ok(())
    }
    fn music(&mut self) {
        let n = match self.page {
            Page::Title => 1,
            Page::Select | Page::Arena => 2,
            _ => self.index.arenas[self.arena].about().1,
        };
        let song = self.index.music.iter().find(|m| m.starts_with(&format!("music/m{n:02}_"))).cloned();
        if self.song != song {
            let path = song.as_ref().map(|s| format!("assets/{s}"));
            sdk::music_file(path.as_deref().map(|path| MusicFile {
                path,
                gain: 0.35,
                looped: true,
                start: 0.,
                loop_at: 0.,
            }));
            self.song = song;
        }
    }
    fn go(&mut self, page: Page) {
        self.page = page;
        self.clock = 0;
        self.paused = None;
        if page != Page::Battle {
            self.fight = None;
        }
        if page == Page::Select {
            self.locked = [false; 2];
        }
        sdk::duck(false);
        sdk::share_keyboard(self.mode == PLAYER && matches!(page, Page::Select | Page::Battle));
        sdk::release_keys();
        sdk::touch_menu(page != Page::Battle);
        self.music();
    }

    fn load(&mut self) -> Result<()> {
        self.view.stage(&self.index.arenas[self.arena])?;
        if self.picks[0] == self.picks[1] {
            // The next costume is the same clothes in the other player's colour.
            self.picks[1].costume = cycle(self.picks[1].costume, 1, self.fighter(1).costumes.len());
        }
        for (i, pick) in self.picks.into_iter().enumerate().take(if self.mode == GALLERY { 1 } else { 2 }) {
            self.view.load(i, &self.index.fighters[pick.id], pick.costume)?;
        }
        if self.mode == GALLERY {
            self.clip = 0;
            self.go(Page::Gallery);
            return Ok(());
        }
        let [Some(a), Some(b)] = &mut self.view.fighters else { anyhow::bail!("no fighters") };
        let mut kits = [Kit::new(a)?, Kit::new(b)?];
        // The victim's half of a throw is in the thrower's file.
        for pair in &mut kits[0].throws {
            pair[1].clip = b.adopt(a, pair[1].clip)?;
        }
        for pair in &mut kits[1].throws {
            pair[1].clip = a.adopt(b, pair[1].clip)?;
        }
        self.fight = Some(Fight::new(kits, self.index.arenas[self.arena].walls.clone(), self.mode == PRACTICE));
        self.go(Page::Battle);
        Ok(())
    }

    fn sound(&self, name: &str, volume: f32) {
        let path = format!("assets/sfx/effects/{name}.wav");
        if sdk::file_size(&path).is_some() {
            sdk::sound_file(SoundFile { path: &path, volume, speed: 1., voice: None, loop_at: None });
        }
    }
    /// The disc does not say which sound is for what: these were picked by their shape.
    fn sounds(&mut self) {
        let Some(f) = &mut self.fight else { return };
        let (n, events) = (f.ticks, std::mem::take(&mut f.events));
        for e in events {
            match e {
                Event::Swing => self.sound(["common_066", "common_069", "common_070"][n as usize % 3], 0.5),
                Event::Block => self.sound("common_035", 0.6),
                Event::Fight => self.sound("system_008", 0.7),
                Event::Over => self.sound("common_058", 0.9),
                Event::Hit { side, heavy } => {
                    self.sound(if heavy { "common_047" } else { ["common_041", "common_045"][n as usize % 2] }, 0.9);
                    self.sound(&format!("{}_{:03}", self.fighter(side).id, n % 4), 0.7);
                }
                Event::Slam(side) => {
                    self.sound("common_048", 1.);
                    self.sound(&format!("{}_{:03}", self.fighter(side).id, 4 + n % 4), 0.8);
                }
            }
        }
    }

    fn battle(&mut self, input: &Input) {
        let Some(f) = &mut self.fight else { return };
        if let Some(row) = &mut self.paused {
            match input.keys.first().map(|k| k.1) {
                Some(Key::Up) => *row = cycle(*row, -1, PAUSE.len()),
                Some(Key::Down) => *row = cycle(*row, 1, PAUSE.len()),
                Some(Key::Back) => (self.paused, _) = (None, sdk::duck(false)),
                Some(Key::Start | Key::Button(_)) => match *row {
                    0 => (self.paused, _) = (None, sdk::duck(false)),
                    1 => self.go(Page::Select),
                    _ => self.go(Page::Title),
                },
                _ => {}
            }
            return;
        }
        let over = f.finished() && matches!(f.phase, fight::Phase::Over(n) if n > 150);
        match input.keys.first().map(|k| k.1) {
            Some(Key::Start) if over => return self.go(Page::Loading),
            Some(Key::Back) if over => return self.go(Page::Select),
            Some(Key::Start | Key::Back) => {
                (self.paused, _) = (Some(0), sdk::duck(true));
                sdk::release_keys();
                return;
            }
            _ if input.blurred && self.mode != WATCH => {
                (self.paused, _) = (Some(0), sdk::duck(true));
                return;
            }
            _ if over && self.mode == WATCH => return self.go(Page::Loading),
            _ => {}
        }
        let mut pads = [input.pads[0], input.pads[1]];
        match self.mode {
            0 => pads[1] = self.cpu[1].pad(f, 1),
            PRACTICE => pads[1] = 0,
            WATCH => pads = [self.cpu[0].pad(f, 0), self.cpu[1].pad(f, 1)],
            _ => {}
        }
        f.tick(pads);
        self.sounds();
    }

    fn select(&mut self, side: usize, key: Key) {
        // Alone, one player picks for both sides in turn.
        let side = if self.mode == PLAYER { side.min(1) } else { usize::from(self.locked[0]) };
        let count = self.index.fighters.len();
        let costumes = self.fighter(side).costumes.len();
        let p = &mut self.picks[side];
        match key {
            Key::Back if self.locked.contains(&true) => return self.locked = [false; 2],
            Key::Back => return self.go(Page::Title),
            _ if self.locked[side] => return,
            Key::Left => *p = Pick { id: cycle(p.id, -1, count), costume: 0 },
            Key::Right => *p = Pick { id: cycle(p.id, 1, count), costume: 0 },
            Key::Up => p.costume = cycle(p.costume, -1, costumes),
            Key::Down => p.costume = cycle(p.costume, 1, costumes),
            Key::Start | Key::Button(_) => self.locked[side] = true,
        }
        if self.locked == [true; 2] || self.locked[0] && self.mode == GALLERY {
            self.go(Page::Arena);
        }
    }

    fn menu(&mut self, side: usize, key: Key) {
        if self.page != Page::Gallery {
            self.sound(if matches!(key, Key::Start | Key::Button(_)) { "system_008" } else { "system_005" }, 0.5);
        }
        match (self.page, key) {
            (Page::Title, Key::Up | Key::Left) => self.mode = cycle(self.mode, -1, MODES.len()),
            (Page::Title, Key::Down | Key::Right) => self.mode = cycle(self.mode, 1, MODES.len()),
            (Page::Title, Key::Back) => sdk::exit(""),
            (Page::Title, _) => self.go(Page::Select),
            (Page::Select, _) => self.select(side, key),
            (Page::Arena, Key::Left | Key::Up) => self.arena = cycle(self.arena, -1, self.index.arenas.len()),
            (Page::Arena, Key::Right | Key::Down) => self.arena = cycle(self.arena, 1, self.index.arenas.len()),
            (Page::Arena, Key::Back) => self.go(Page::Select),
            (Page::Arena, _) => self.go(Page::Loading),
            (Page::Gallery, Key::Button(b @ (0 | 1))) => {
                let clips = self.view.fighters[0].as_ref().map_or(1, |m| m.names.len());
                self.clip = cycle(self.clip, if b == 0 { -1 } else { 1 }, clips);
                self.clock = 0;
            }
            (Page::Gallery, Key::Button(_)) => self.still = !self.still,
            (Page::Gallery, Key::Start | Key::Back) => self.go(Page::Select),
            _ => {}
        }
    }

    fn tick(&mut self, input: &Input) -> Result<()> {
        if self.page != Page::Gallery || !self.still {
            self.clock += 1;
        }
        match self.page {
            Page::Battle => self.battle(input),
            Page::Loading if self.clock > 2 => self.load()?,
            Page::Loading => {}
            _ => {
                if self.page == Page::Gallery {
                    let held = |b| f32::from(u8::from(input.pads[0] & b != 0));
                    self.yaw += (held(button::RIGHT) - held(button::LEFT)) * 0.04;
                    self.far = (self.far + (held(button::DOWN) - held(button::UP)) * 0.05).clamp(1.5, 9.);
                }
                for &(side, key) in &input.keys {
                    self.menu(usize::from(side), key);
                }
            }
        }
        Ok(())
    }

    fn draw(&mut self, size: [f32; 2]) -> Result<()> {
        let aspect = (size[0] / size[1].max(1.)).max(0.3);
        match (self.page, &self.fight) {
            (Page::Battle, Some(f)) => self.view.battle(f, &self.index.arenas[self.arena], aspect)?,
            (Page::Gallery, _) => {
                let secs = self.view.fighters[0].as_mut().context("no fighter")?.secs(self.clip)?;
                let time = (self.clock as f32 / 60.) % secs.max(0.02);
                self.view.show((self.clip, time), self.yaw, self.far)?;
            }
            (Page::Select | Page::Arena, _) => {
                self.pictures()?;
                sdk::scene::show(None);
            }
            _ => sdk::scene::show(None),
        }
        sdk::draw(ui::draw(self, size));
        Ok(())
    }
}

struct App(Option<Garouden>);

impl App {
    fn run(&mut self, step: impl FnOnce(&mut Garouden) -> Result<()>) {
        if let Some(g) = &mut self.0
            && let Err(e) = step(g)
        {
            sdk::exit(&format!("Garouden: {e:#}"));
            self.0 = None;
        }
    }
}
impl Game for App {
    fn new() -> Self {
        sdk::log_panics();
        let game = Garouden::open();
        if let Err(e) = &game {
            sdk::exit(&format!("Garouden: {e:#}"));
        }
        Self(game.ok())
    }
    fn tick(&mut self, input: &Input) {
        self.run(|g| g.tick(input));
    }
    fn draw(&mut self, size: [f32; 2]) {
        self.run(|g| g.draw(size));
    }
}
sdk::game!(App);

#[cfg(test)]
mod tests;
