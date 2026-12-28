//! The menus and the fight's display, on a 960 x 540 page in the middle of the screen.
use crate::{
    GALLERY, Garouden, MODES, PAUSE, PLAYER, PRACTICE, Page, WATCH,
    fight::{Fight, GOAL, HP, Phase},
};
use kumite_sdk::{Align, Draw, Row};

type Color = [u8; 4];
const WHITE: Color = [245, 240, 228, 255];
const GOLD: Color = [255, 205, 84, 255];
const RED: Color = [196, 28, 24, 255];
const FAINT: Color = [172, 160, 146, 255];
const SHADE: Color = [12, 8, 8, 205];

pub const LOGO: u32 = 1;
pub const FIRE: u32 = 2;
pub const WORDS: u32 = 3;
/// The two portraits, then the arena's photo.
pub const PICKS: u32 = 4;

struct Canvas {
    scale: f32,
    x: f32,
    y: f32,
    list: Vec<Draw>,
}

impl Canvas {
    fn at(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        [self.x + x * self.scale, self.y + y * self.scale, w * self.scale, h * self.scale]
    }
    fn rect(&mut self, at: [f32; 4], color: Color) {
        self.list.push(Draw::Rect { at: self.at(at), round: 0., color });
    }
    fn image(&mut self, texture: u32, at: [f32; 4], from: [f32; 4], tint: Color) {
        self.list.push(Draw::Image { texture, at: self.at(at), from, tint });
    }
    fn text(&mut self, x: f32, y: f32, size: f32, text: &str, color: Color, align: Align) {
        let at = [self.x + x * self.scale, self.y + y * self.scale];
        let size = size * self.scale;
        self.list.push(Draw::Text { text: text.into(), at, size, align, row: Row::Middle, mono: false, color });
    }
    fn center(&mut self, y: f32, size: f32, text: &str, color: Color) {
        self.text(480., y, size, text, color, Align::Center);
    }
    /// The whole screen, in the page's units.
    fn all(&self) -> [f32; 4] {
        let (x, y) = (self.x / self.scale, self.y / self.scale);
        [-x, -y, 960. + 2. * x, 540. + 2. * y]
    }
    fn fire(&mut self, clock: u32, tint: Color) {
        let k = clock / 4 % 16;
        let from = [(k % 4) as f32 / 4., (k / 4) as f32 / 4., 0.25, 0.25];
        self.image(FIRE, self.all(), from, tint);
    }
    /// A part of the disc's sheet of fight calls, 512 x 256, its middle at this height.
    fn call(&mut self, y: f32, parts: &[[f32; 4]], scale: f32) {
        let width: f32 = parts.iter().map(|p| p[2] + 10.).sum::<f32>() * scale;
        let mut x = 480. - width / 2.;
        for [u, v, w, h] in parts {
            let at = [x, y - h * scale / 2., w * scale, h * scale];
            self.image(WORDS, at, [u / 512., v / 256., w / 512., h / 256.], [255; 4]);
            x += (w + 10.) * scale;
        }
    }
    fn footer(&mut self, text: &str) {
        let [x, _, w, _] = self.all();
        self.rect([x, 500., w, 28.], SHADE);
        self.center(514., 15., text, WHITE);
    }
}

pub fn draw(g: &Garouden, [w, h]: [f32; 2]) -> Vec<Draw> {
    let scale = (w / 960.).min(h / 540.).max(0.01);
    let mut c = Canvas { scale, x: (w - 960. * scale) / 2., y: (h - 540. * scale) / 2., list: vec![] };
    match g.page {
        Page::Title => title(&mut c, g),
        Page::Select => select(&mut c, g),
        Page::Arena => arena(&mut c, g),
        Page::Loading => {
            c.fire(g.clock, [90, 90, 90, 255]);
            c.center(270., 26., "LOADING", WHITE);
        }
        Page::Battle => {
            if let Some(f) = &g.fight {
                battle(&mut c, g, f);
            }
        }
        Page::Gallery => {
            let names = g.view.fighters[0].as_ref().map_or(&[][..], |m| &m.names);
            c.rect([0., 14., 960., 34.], SHADE);
            c.text(20., 31., 19., g.fighter(0).name(), GOLD, Align::Left);
            let name = names.get(g.clip).map_or("", |n| n);
            c.text(940., 31., 17., &format!("{name}   {} / {}", g.clip + 1, names.len()), WHITE, Align::Right);
            c.footer("U / I  Motion     J  Pause     Arrows  Turn and zoom     Enter  Back");
        }
    }
    c.list
}

fn title(c: &mut Canvas, g: &Garouden) {
    c.fire(g.clock, [255; 4]);
    c.image(LOGO, [224., 24., 512., 256.], [0., 0., 1., 1.], [255; 4]);
    for (i, name) in MODES.iter().enumerate() {
        let y = 300. + 36. * i as f32;
        let on = i == g.mode;
        c.rect([350., y - 16., 260., 32.], if on { RED } else { SHADE });
        c.center(y, 20., name, if on { WHITE } else { FAINT });
    }
    c.footer("Up / Down  Choose     Enter  Start     Esc  Quit");
}

fn select(c: &mut Canvas, g: &Garouden) {
    c.fire(g.clock, [80, 70, 70, 255]);
    c.center(34., 26., "SELECT YOUR FIGHTER", GOLD);
    let sides = if g.mode == GALLERY { 1 } else { 2 };
    for i in 0..sides {
        let x = if sides == 1 { 480. } else { 250. + 460. * i as f32 };
        let turn = g.mode == PLAYER || i == usize::from(g.locked[0]);
        let edge = if g.locked[i] {
            GOLD
        } else if turn {
            RED
        } else {
            [70, 60, 56, 255]
        };
        c.rect([x - 113., 65., 226., 370.], edge);
        c.rect([x - 110., 68., 220., 364.], [24, 18, 18, 255]);
        if g.shown[i].is_some() {
            c.image(PICKS + i as u32, [x - 91., 68., 182., 364.], [0., 0., 1., 1.], [255; 4]);
        } else {
            c.text(x, 250., 15., "NO PORTRAIT ON THE DISC", FAINT, Align::Center);
        }
        let (f, pick) = (g.fighter(i), g.picks[i]);
        c.text(x, 452., 22., f.name(), if turn { WHITE } else { FAINT }, Align::Center);
        let costume = f.costumes.get(pick.costume).map_or(String::new(), |s| s.to_uppercase());
        let who = match (g.locked[i], g.mode) {
            (true, _) => "READY",
            (_, WATCH) => "CPU",
            (_, 0 | PRACTICE) if i == 1 => "CPU",
            _ => ["1P", "2P"][i],
        };
        c.text(x, 476., 14., &format!("{who}     {costume}"), FAINT, Align::Center);
    }
    c.footer("Left / Right  Fighter     Up / Down  Costume     J or Enter  Choose     Esc  Back");
}

fn arena(c: &mut Canvas, g: &Garouden) {
    c.fire(g.clock, [80, 70, 70, 255]);
    c.center(34., 26., "SELECT THE ARENA", GOLD);
    c.rect([157., 77., 646., 326.], RED);
    c.rect([160., 80., 640., 320.], [24, 18, 18, 255]);
    if g.shown[2].is_some() {
        c.image(PICKS + 2, [160., 80., 640., 320.], [0., 0., 1., 1.], [255; 4]);
    } else {
        c.center(240., 15., "NO PHOTO ON THE DISC", FAINT);
    }
    c.center(430., 24., g.index.arenas[g.arena].about().0, WHITE);
    c.center(458., 14., &format!("{} / {}", g.arena + 1, g.index.arenas.len()), FAINT);
    c.footer("Left / Right  Arena     Enter  Fight     Esc  Back");
}

fn battle(c: &mut Canvas, g: &Garouden, f: &Fight) {
    for (i, p) in f.players.iter().enumerate() {
        let left = i == 0;
        let (x, align) = if left { (40., Align::Left) } else { (520., Align::Right) };
        let bar = |hp: i32| 400. * hp as f32 / HP as f32;
        c.rect([x - 3., 25., 406., 22.], [10, 8, 8, 230]);
        for (hp, color) in [(p.trail, RED), (p.hp, if p.hp > 25 { GOLD } else { [255, 120, 50, 255] })] {
            // It empties away from the middle.
            c.rect([if left { x + 400. - bar(hp) } else { x }, 28., bar(hp), 16.], color);
        }
        c.text(if left { x } else { x + 400. }, 60., 17., g.fighter(i).name(), WHITE, align);
        for k in 0..GOAL {
            let at = if left { x + 384. - 22. * f32::from(k) } else { x + 22. * f32::from(k) };
            c.rect([at, 53., 16., 12.], if k < f.wins[i] { GOLD } else { [60, 50, 48, 220] });
        }
        if p.combo > 1 {
            let at = if left { 920. } else { 40. };
            let align = if left { Align::Right } else { Align::Left };
            c.text(at, 110., 24., &format!("{} HITS", p.combo), GOLD, align);
        }
    }
    let time = if f.practice { "--".into() } else { format!("{:02}", f.time.div_ceil(60)) };
    c.rect([448., 18., 64., 38.], [10, 8, 8, 230]);
    c.center(37., 32., &time, WHITE);

    // The sheet's words: Round, 1 to 5, Ready?, Fight!, Time up, draw, decided.
    const ROUND: [f32; 4] = [14., 0., 122., 60.];
    const NUMBER: [[f32; 4]; 3] = [[153., 0., 26., 60.], [181., 0., 30., 60.], [212., 0., 30., 60.]];
    match f.phase {
        Phase::Ready(n) if n < 60 => c.call(220., &[ROUND, NUMBER[usize::from(f.round.clamp(1, 3) - 1)]], 1.6),
        Phase::Ready(_) => c.call(220., &[[172., 62., 144., 62.]], 1.9),
        Phase::Over(n) => {
            let word = match f.winner() {
                None => [12., 186., 172., 58.],
                Some(_) if f.players.iter().all(|p| p.hp > 0) => [332., 62., 162., 62.],
                _ => [200., 186., 98., 58.],
            };
            if n < 110 {
                c.call(220., &[word], 1.9);
            } else if let Some(w) = f.winner() {
                c.rect([240., 196., 480., 48.], SHADE);
                c.center(220., 28., &format!("{} WINS", g.fighter(w).name()), GOLD);
            }
            if f.finished() && n > 150 && g.mode != WATCH {
                c.footer("Enter  Again     Esc  Select fighters");
            }
        }
        _ => {}
    }
    if let Some(row) = g.paused {
        c.rect(c.all(), [0, 0, 0, 165]);
        for (i, name) in PAUSE.iter().enumerate() {
            let y = 130. + 38. * i as f32;
            c.rect([350., y - 16., 260., 32.], if i == row { RED } else { SHADE });
            c.center(y, 20., name, if i == row { WHITE } else { FAINT });
        }
        let help = [
            "U  left punch     I  right punch     J  left kick     K  right kick",
            "Forward or Down with a button: other strikes     U + I: throw, or break one",
            "Back: guard     Down + Back: low guard     Up / Down: sidestep",
            "When a strike lands or is guarded, press the next one: up to three",
        ];
        for (i, line) in help.iter().enumerate() {
            c.center(290. + 30. * i as f32, 16., line, WHITE);
        }
        if g.mode == PLAYER {
            c.center(420., 16., "One keyboard:   1P  WASD, F G V B       2P  arrows, ; ' . /", GOLD);
        }
    }
}
