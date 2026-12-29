//! Garouden Breakblow for OpenKumite: fights on one computer or online with the player's own converted disc.
#![cfg_attr(not(feature = "game"), allow(dead_code))]
mod body;
mod cpu;
pub mod fight;
pub mod model;
mod moves;
mod online;
mod pose;
mod screen;
mod ui;
mod view;

use anyhow::{Context, Result, ensure};
use cpu::Cpu;
use fight::{Event, Fight, HP, Mode, Rules};
use kumite_sdk::{self as sdk, Game, Input, Key, MusicFile, SoundFile, button};
use moves::Kit;
use online::Online;
use screen::Screen;
use serde::Deserialize;

/// The rows of the versus window. The disc's own are the first four.
pub const RIVALS: [(Course, &str); 6] = [
    (Course::Cpu, "CPU"),
    (Course::Two, "2P"),
    (Course::Machines, "CPU VS CPU"),
    (Course::Watch, "WATCH"),
    (Course::Teams, "2 VS 2"),
    (Course::Free, "FREE FOR ALL"),
];
/// The disc's faces on the choice of fighters, by row. The others are on a page of their own.
const GRID: [u32; 22] = [3, 26, 22, 30, 4, 1, 8, 11, 2, 27, 6, 12, 25, 21, 18, 5, 83, 9, 7, 10, 13, 84];
pub const ROW: usize = 11;
const CELLS: usize = 2 * ROW;
/// Seconds of the select scene's clip: it has come in, and it has gone.
pub const SELECT_IN: f32 = 1.875;
pub const SECONDS: [u32; 4] = [30, 60, 90, 0];

/// What is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Course {
    Cpu,
    Two,
    Machines,
    /// Any two fighters, chosen by the game.
    Watch,
    Teams,
    Free,
    Survival,
    Training,
    Gallery,
}

#[derive(Deserialize)]
pub struct Index {
    format: u32,
    pub fighters: Vec<Fighter>,
    pub arenas: Vec<Arena>,
    pub pictures: Vec<String>,
    screens: Vec<String>,
    pub music: Vec<String>,
}
#[derive(Deserialize)]
pub struct Fighter {
    id: String,
    pub file: String,
    pub costumes: Vec<String>,
}
#[derive(Deserialize)]
pub struct Arena {
    id: String,
    pub file: String,
    pub walls: Vec<Vec<[f32; 2]>>,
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

impl Index {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut index: Self = serde_json::from_slice(bytes)?;
        ensure!(index.format == 3 && index.fighters.len() > 1 && !index.arenas.is_empty(), "build this pak again");
        // The dojo again, with a box in its middle that was never finished: the disc's own game does not use it.
        index.arenas.retain(|a| a.id != "ring14");
        // shortcut: a guess, until the edge of the cherry trees is known: they have no collision file.
        index.arenas.iter_mut().filter(|a| a.walls.is_empty()).for_each(|a| a.walls = vec![square(6., 6.)]);
        Ok(index)
    }
    /// The fighters by their places on the choice.
    pub fn order(&self) -> Vec<usize> {
        let place = |i: &usize| {
            let n = self.fighters[*i].number();
            GRID.iter().position(|g| *g == n).unwrap_or(CELLS + *i)
        };
        let mut order: Vec<usize> = (0..self.fighters.len()).collect();
        order.sort_by_key(place);
        order
    }
    /// The file of a portrait by the disc for a fighter's costume, or of the fighter in other clothes. Some have none.
    pub fn portrait(&self, fighter: &Fighter, costume: usize) -> Option<&str> {
        let label = fighter.costumes.get(costume)?;
        let mut words = label.split(' ').skip(1);
        let (number, player) = (words.next()?, words.next()?.get(..1)?);
        let who = fighter.id.trim_start_matches('c');
        let tries = [format!("_Lp{player}_{who}_{number}"), format!("_Lp1_{who}_{number}")];
        let has = |n: String| self.pictures.iter().find(|p| p.ends_with(&format!("{n}.png"))).map(String::as_str);
        tries.into_iter().find_map(has).or_else(|| (0..5).find_map(|n| has(format!("_Lp1_{who}_{n}"))))
    }
}

impl Fighter {
    pub fn number(&self) -> u32 {
        self.id.trim_start_matches('c').parse().unwrap_or(0)
    }
    /// As the game's menus write it, which have no names for the last four.
    pub fn name(&self) -> &'static str {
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

/// The sounds of an event, and how loud. The disc does not say which one is for what: these were picked by their shape.
pub(crate) fn heard(event: Event, n: u32, who: impl Fn(usize) -> u32) -> Vec<(String, f32)> {
    let one = |name: &str, volume| (name.to_owned(), volume);
    // The first of them has ten voices from 0 on, the others from 10. The other Tanba speaks as Tanba.
    let voice = |side, k: u32| match who(side) {
        1 | 90 => format!("c01_{k:03}"),
        id => format!("c{id:02}_{:03}", 10 + k),
    };
    match event {
        Event::Swing => vec![one(["common_066", "common_069", "common_070"][n as usize % 3], 0.5)],
        Event::Block => vec![one("common_035", 0.6)],
        Event::Fight => vec![one("system_008", 0.7)],
        Event::Over => vec![one("common_058", 0.9)],
        Event::Hit { side, heavy } => {
            let blow = if heavy { "common_047" } else { ["common_041", "common_045"][n as usize % 2] };
            vec![one(blow, 0.9), (voice(side, n % 4), 0.7)]
        }
        Event::Slam(side) => vec![one("common_048", 1.), (voice(side, 4 + n % 4), 0.8)],
    }
}

impl Arena {
    pub fn number(&self) -> u32 {
        self.id.trim_start_matches("ring").parse().unwrap_or(0)
    }
    /// What it shows, and its song's number. The songs are named after their places.
    pub fn about(&self) -> (&'static str, u32) {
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
    Menu,
    /// The choice of the other side, over the choice of fighters.
    Rival,
    Select,
    Arena,
    /// Shown for a picture before the models are read.
    Loading,
    Battle,
    Gallery,
    Options,
    Online,
}

struct Screens {
    title: Screen,
    select: Screen,
    stage: Screen,
    fight: Screen,
    list: Screen,
}

struct Garouden {
    index: Index,
    /// The fighters by their places on the choice.
    order: Vec<usize>,
    screens: Screens,
    view: view::View,
    page: Page,
    clock: u32,
    seed: u32,
    /// The mode menu's row, the one before it, and since when.
    row: usize,
    before: usize,
    moved: u32,
    rival: usize,
    course: Course,
    /// The players at this game, the first of the fighters.
    humans: usize,
    picks: [Pick; 4],
    locked: [bool; 4],
    arena: usize,
    /// The fighters whose faces come from their drawn portraits.
    drawn: Vec<usize>,
    /// The portraits and the arena's photo in the engine's textures.
    shown: [Option<String>; 5],
    fight: Option<Fight>,
    cpu: Vec<Cpu>,
    /// The row of the pause or of the end of a match.
    paused: Option<usize>,
    /// Matches won since the choice of the other side.
    score: [u32; 2],
    /// Opponents beaten in a row, and the health left for the next.
    beaten: u32,
    health: i32,
    /// Rounds to win, index into `SECONDS`, how well the computer plays.
    options: [u8; 3],
    option: usize,
    note: &'static str,
    online: Online,
    clip: usize,
    still: bool,
    yaw: f32,
    far: f32,
    song: Option<String>,
}

impl Garouden {
    fn open() -> Result<Self> {
        let index = Index::parse(&read("index.json")?)?;
        let order = index.order();
        let scene = |id: &str, base, eye| {
            let of = |f: &&String| f.split('/').next_back().is_some_and(|n| n.starts_with(id));
            Screen::open(index.screens.iter().find(of).with_context(|| format!("no scene {id}"))?, base, eye)
        };
        // Each eye is where the scene's own background fills the screen.
        let screens = Screens {
            title: scene("5320", 100, 87.7)?,
            select: scene("5390", 200, 80.6)?,
            stage: scene("5589", 300, 80.)?,
            fight: scene("5225", 400, 80.)?,
            list: scene("5306", 500, 80.)?,
        };
        let options = sdk::saved("options").and_then(|s| <[u8; 3]>::try_from(s).ok());
        let options = options.filter(|o| (1..=3).contains(&o[0]) && o[1] < 4 && o[2] < 3).unwrap_or([2, 1, 1]);
        let mut g = Self {
            index,
            order,
            screens,
            view: view::View::open()?,
            page: Page::Title,
            clock: 0,
            seed: 1,
            row: 1,
            before: 1,
            moved: 0,
            rival: 0,
            course: Course::Cpu,
            humans: 1,
            picks: [0, 3, 1, 2].map(|id| Pick { id, costume: 0 }),
            locked: [false; 4],
            arena: 1,
            drawn: vec![],
            shown: [const { None }; 5],
            fight: None,
            cpu: vec![],
            paused: None,
            score: [0; 2],
            beaten: 0,
            health: HP,
            options,
            option: 0,
            note: "",
            online: Online::load(),
            clip: 0,
            still: false,
            yaw: 1.,
            far: 4.,
            song: None,
        };
        for (i, id) in ui::KAO.iter().enumerate() {
            g.picture(ui::FACES + i as u32, &format!("_tx_kao{:02}", id.1))?;
        }
        // Those the disc has no face of, as the builder drew them.
        for i in 0..g.index.fighters.len() {
            let who = format!("/own_Lp1_{:02}_", g.index.fighters[i].number());
            if let Some(file) = g.index.pictures.iter().find(|p| p.contains(&who)) {
                let name = file.trim_end_matches(".png").to_owned();
                g.picture(ui::DRAWN + i as u32, &name)?;
                g.drawn.push(i);
            }
        }
        sdk::touch_menu(true);
        g.music();
        Ok(g)
    }
    /// Any number below this one, the same on all computers of an online match.
    fn any(&mut self, count: usize) -> usize {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as usize % count.max(1)
    }
    fn mode(&self) -> Mode {
        match self.course {
            Course::Teams => Mode::Teams,
            Course::Free => Mode::Free,
            _ => Mode::Duel,
        }
    }
    /// How many fight.
    fn count(&self) -> usize {
        match self.course {
            Course::Teams | Course::Free => 4,
            Course::Gallery => 1,
            _ => 2,
        }
    }
    /// How many are chosen: the others are the game's choice.
    fn chosen(&self) -> usize {
        if self.course == Course::Survival { 1 } else { self.count() }
    }
    /// To the choice of fighters.
    fn begin(&mut self, course: Course, humans: usize) {
        (self.course, self.humans, self.beaten, self.health) = (course, humans, 0, HP);
        self.go(Page::Select);
    }
    /// The next opponent and arena of a survival, or both fighters to watch.
    fn draw_lots(&mut self) {
        for i in 0..2 {
            if self.course == Course::Watch || self.course == Course::Survival && i == 1 {
                let id = self.any(self.index.fighters.len());
                self.picks[i] = Pick { id, costume: 0 };
            }
        }
        if matches!(self.course, Course::Watch | Course::Survival) {
            self.arena = self.any(self.index.arenas.len());
        }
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
    /// The disc's portrait of this pick.
    fn portrait(&self, side: usize) -> Option<String> {
        let file = self.index.portrait(self.fighter(side), self.picks[side].costume)?;
        Some(file.trim_end_matches(".png").to_owned())
    }
    /// Keeps the menu's pictures on the current picks.
    fn pictures(&mut self) -> Result<()> {
        let photo = format!("_ss_ring{:02}", self.index.arenas[self.arena].number());
        let photo = self.index.pictures.iter().any(|p| p.ends_with(&format!("{photo}.png"))).then_some(photo);
        for (i, want) in [0, 1, 2, 3].map(|i| self.portrait(i)).into_iter().chain([photo]).enumerate() {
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
            Page::Battle | Page::Loading | Page::Gallery => self.index.arenas[self.arena].about().1,
            _ => 2,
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
        (self.clock, self.moved) = (0, 0);
        (self.paused, self.note) = (None, "");
        if page != Page::Battle {
            self.fight = None;
        }
        if matches!(page, Page::Title | Page::Menu | Page::Rival | Page::Online) {
            self.online.leave();
        }
        if page == Page::Rival {
            self.score = [0; 2];
        }
        if page == Page::Select {
            self.locked = [false; 4];
        }
        if page == Page::Loading {
            self.draw_lots();
        }
        sdk::duck(false);
        let share = self.humans > 1 && !self.online.open;
        sdk::share_keyboard(share && matches!(page, Page::Select | Page::Battle));
        sdk::release_keys();
        sdk::touch_menu(page != Page::Battle);
        self.music();
    }

    fn load(&mut self) -> Result<()> {
        self.view.stage(&self.index.arenas[self.arena])?;
        let count = self.count();
        for i in 1..count {
            // The next costume is the same clothes in the other player's colour.
            for _ in 0..self.fighter(i).costumes.len() {
                if !self.picks[..i].contains(&self.picks[i]) {
                    break;
                }
                self.picks[i].costume = cycle(self.picks[i].costume, 1, self.fighter(i).costumes.len());
            }
        }
        for (i, pick) in self.picks.into_iter().enumerate().take(count) {
            self.view.load(i, &self.index.fighters[pick.id], pick.costume)?.forget();
        }
        if self.course == Course::Gallery {
            self.clip = 0;
            self.go(Page::Gallery);
            return Ok(());
        }
        let mut kits = vec![];
        for m in self.view.fighters.iter_mut().take(count) {
            kits.push(Kit::new(m.as_mut().context("no fighter")?)?);
        }
        // The victim's half of a throw is in the thrower's file.
        for (i, kit) in kits.iter_mut().enumerate() {
            for j in 0..count {
                let mut clips = vec![];
                if let Ok([Some(a), Some(b)]) = self.view.fighters.get_disjoint_mut([i, j]) {
                    for pair in &kit.throws {
                        clips.push(b.adopt(a, pair[1].clip)?);
                    }
                }
                kit.victims.push(clips);
            }
        }
        let [goal, seconds, level] = if self.online.open { [2, 1, 1] } else { self.options };
        let survival = self.course == Course::Survival;
        let rules = Rules {
            mode: self.mode(),
            goal: if survival { 1 } else { goal },
            seconds: SECONDS[usize::from(seconds)] * if self.mode() == Mode::Duel { 2 } else { 3 } / 2,
            practice: self.course == Course::Training,
        };
        let mut fight =
            Fight::new(rules, kits.into_iter().map(Into::into).collect(), self.index.arenas[self.arena].walls.clone());
        if survival {
            (fight.players[0].hp, fight.players[0].trail) = (self.health, self.health);
        }
        let seed = self.seed;
        self.cpu = (0..4).map(|i| Cpu::new(seed.wrapping_add(7919 * i), u32::from(level))).collect();
        self.fight = Some(fight);
        self.go(Page::Battle);
        Ok(())
    }

    fn sound(&self, name: &str, volume: f32) {
        let path = format!("assets/sfx/effects/{name}.wav");
        if sdk::file_size(&path).is_some() {
            sdk::sound_file(SoundFile { path: &path, volume, speed: 1., voice: None, loop_at: None });
        }
    }
    fn sounds(&mut self) {
        let Some(f) = &mut self.fight else { return };
        let (n, events) = (f.ticks, std::mem::take(&mut f.events));
        for (name, volume) in events.into_iter().flat_map(|e| heard(e, n, |side| self.fighter(side).number())) {
            self.sound(&name, volume);
        }
    }

    fn battle(&mut self, input: &Input) {
        let Some(f) = &mut self.fight else { return };
        let over = f.finished() && matches!(f.phase, fight::Phase::Over(n) if n > 150);
        if over {
            let won = f.champion();
            if self.paused.is_none() {
                if let Some(wins) = won.and_then(|w| self.score.get_mut(w)) {
                    *wins += 1;
                }
                if self.course == Course::Watch {
                    return self.go(Page::Loading);
                }
                if self.course == Course::Survival && won == Some(0) {
                    self.health = (f.players[0].hp + HP * 3 / 10).min(HP);
                    self.beaten += 1;
                    return self.go(Page::Loading);
                }
                sdk::release_keys();
                self.paused = Some(0);
                return;
            }
        }
        if let Some(row) = &mut self.paused {
            match input.keys.first().map(|k| k.1) {
                Some(Key::Up) => *row = cycle(*row, -1, 3),
                Some(Key::Down) => *row = cycle(*row, 1, 3),
                Some(Key::Back) if !over => (self.paused, _) = (None, sdk::duck(false)),
                Some(Key::Start | Key::Button(_)) => match *row {
                    0 => {
                        if self.course == Course::Survival {
                            (self.beaten, self.health) = (0, HP);
                        }
                        self.go(Page::Loading);
                    }
                    1 => self.go(Page::Select),
                    _ => self.go(Page::Menu),
                },
                _ => {}
            }
            return;
        }
        let stop = input.keys.iter().any(|k| matches!(k.1, Key::Start | Key::Back));
        if stop || input.blurred && self.humans > 0 && !self.online.open {
            (self.paused, _) = (Some(0), sdk::duck(true));
            sdk::release_keys();
            return;
        }
        let mut pads = input.pads;
        for (i, pad) in pads.iter_mut().enumerate().skip(self.humans) {
            let plays = self.course != Course::Training && i < f.players.len();
            *pad = if plays { self.cpu[i].pad(f, i) } else { 0 };
        }
        f.tick(pads);
        self.sounds();
    }

    /// Whose fighter this player chooses now: the first one chooses the computer's too.
    fn side(&self, player: usize) -> Option<usize> {
        let own = (player < self.humans).then_some(player).filter(|p| !self.locked[*p]);
        let rest = || (self.humans..self.chosen()).find(|i| !self.locked[*i]).filter(|_| player == 0);
        own.or_else(rest)
    }
    fn select(&mut self, player: usize, key: Key) {
        // One keyboard or pad chooses for one when no other player is asked for.
        let player = if self.humans < 2 { 0 } else { player };
        if key == Key::Back {
            if self.locked.contains(&true) {
                self.locked = [false; 4];
            } else {
                self.go(if matches!(self.course, Course::Survival | Course::Training | Course::Gallery) {
                    Page::Menu
                } else {
                    Page::Rival
                });
            }
            return;
        }
        let Some(side) = self.side(player) else { return };
        let costumes = self.fighter(side).costumes.len();
        let at = self.order.iter().position(|i| *i == self.picks[side].id).unwrap_or(0);
        let count = self.order.len();
        let to = match key {
            Key::Start | Key::Button(0 | 2) => {
                self.locked[side] = true;
                if self.locked.iter().take(self.chosen()).all(|l| *l) {
                    self.go(if self.course == Course::Survival { Page::Loading } else { Page::Arena });
                }
                return;
            }
            Key::Button(_) => {
                let p = &mut self.picks[side];
                p.costume = cycle(p.costume, 1, costumes);
                return;
            }
            // Along the row, and on to the same row of the other page.
            Key::Left | Key::Right => {
                let (page, row, column) = (at / CELLS, at % CELLS / ROW, at % ROW);
                let columns = ROW * count.div_ceil(CELLS);
                let mut x = page * ROW + column;
                loop {
                    x = cycle(x, if key == Key::Left { -1 } else { 1 }, columns);
                    let to = x / ROW * CELLS + row * ROW + x % ROW;
                    if to < count {
                        break to;
                    }
                }
            }
            _ => Some(if at % CELLS < ROW { at + ROW } else { at - ROW }).filter(|to| *to < count).unwrap_or(at),
        };
        if to != at {
            self.picks[side] = Pick { id: self.order[to], costume: 0 };
        }
    }

    fn set_option(&mut self, key: Key) {
        let by = if key == Key::Left { -1 } else { 1 };
        match key {
            Key::Back => {
                sdk::save("options", &self.options);
                self.go(Page::Menu);
            }
            Key::Up => self.option = cycle(self.option, -1, 3),
            Key::Down => self.option = cycle(self.option, 1, 3),
            _ => {
                let (value, least, count) = [(0, 1, 3), (1, 0, 4), (2, 0, 3)][self.option];
                let o = &mut self.options[value];
                *o = (cycle(usize::from(*o - least), by, count) as u8) + least;
            }
        }
    }

    fn menu(&mut self, side: usize, key: Key) {
        if self.page != Page::Gallery {
            self.sound(if matches!(key, Key::Start | Key::Button(_)) { "system_008" } else { "system_005" }, 0.5);
        }
        let confirm = matches!(key, Key::Start | Key::Button(_));
        let way = match key {
            Key::Up => -1,
            Key::Down => 1,
            _ => 0,
        };
        match (self.page, key) {
            (Page::Title, Key::Back) => sdk::exit(""),
            (Page::Title, _) if confirm => self.go(Page::Menu),
            (Page::Menu, Key::Back) => self.go(Page::Title),
            (Page::Menu, _) if confirm => match self.row {
                0 => self.note = "STORY MODE IS NOT IN THIS VERSION YET",
                1 => self.go(Page::Rival),
                2 => self.begin(Course::Survival, 1),
                3 => self.begin(Course::Training, 1),
                4 => self.begin(Course::Gallery, 1),
                _ => self.go(Page::Options),
            },
            (Page::Menu, _) if way != 0 => {
                (self.before, self.moved, self.note) = (self.row, self.clock, "");
                self.row = cycle(self.row, way, 6);
            }
            (Page::Rival, Key::Back) => self.go(Page::Menu),
            (Page::Rival, Key::Left) => self.humans = self.humans.clamp(2, 4) - 1,
            (Page::Rival, Key::Right) => self.humans = (self.humans + 1).clamp(1, 4),
            (Page::Rival, _) if way != 0 => self.rival = cycle(self.rival, way, RIVALS.len() + 1),
            (Page::Rival, _) => match RIVALS.get(self.rival) {
                None => self.go(Page::Online),
                Some((Course::Watch, _)) => {
                    (self.course, self.humans) = (Course::Watch, 0);
                    self.go(Page::Loading);
                }
                Some(&(course, _)) => {
                    let humans = match course {
                        Course::Cpu => 1,
                        Course::Two => 2,
                        Course::Machines => 0,
                        _ => self.humans.clamp(1, 4),
                    };
                    self.begin(course, humans);
                }
            },
            (Page::Options, _) => self.set_option(key),
            (Page::Online, _) => {
                if self.online.key(key) {
                    self.go(Page::Rival);
                }
            }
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
        if !self.online.open {
            self.online.text(&input.text);
            return self.play(input);
        }
        match self.sync(input) {
            Some(input) => self.play(&input),
            None => Ok(()),
        }
    }
    fn play(&mut self, input: &Input) -> Result<()> {
        self.any(1);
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
                let page = self.page;
                for &(side, key) in &input.keys {
                    self.menu(usize::from(side), key);
                    if self.page != page {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn draw(&mut self, size: [f32; 2]) -> Result<()> {
        let aspect = (size[0] / size[1].max(1.)).max(0.3);
        match (self.page, &self.fight) {
            (Page::Battle, Some(f)) => self.view.battle(f, aspect)?,
            (Page::Gallery, _) => {
                let secs = self.view.fighters[0].as_mut().context("no fighter")?.secs(self.clip)?;
                let time = (self.clock as f32 / 60.) % secs.max(0.02);
                self.view.show((self.clip, time), self.yaw, self.far)?;
            }
            (Page::Rival | Page::Select | Page::Arena, _) => {
                self.pictures()?;
                sdk::scene::show(None);
            }
            _ => sdk::scene::show(None),
        }
        sdk::draw(ui::draw(self, size)?);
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
#[cfg(feature = "game")]
sdk::game!(App);

#[cfg(test)]
mod tests;
