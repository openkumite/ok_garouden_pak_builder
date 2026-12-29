//! The disc's own screens with the game's state in them. What the original has no picture for is written.
use crate::{
    Course, Fighter, Garouden, Page, RIVALS, ROW, SECONDS, SELECT_IN,
    fight::{Fight, HP, LEVEL, Mode, Phase, Player},
    online::{MODES, ROWS},
    screen::{Canvas, Color, Look, Screen},
};
use anyhow::Result;
use kumite_sdk::{Align, Draw};

const WHITE: Color = [245, 240, 228, 255];
const GOLD: Color = [255, 205, 84, 255];
const FAINT: Color = [150, 142, 132, 255];
const SHADE: Color = [10, 8, 8, 190];
/// Of the players and their marks.
const COLORS: [Color; 4] = [[255, 70, 50, 255], [80, 150, 255, 255], [90, 220, 110, 255], [250, 200, 60, 255]];

/// The portraits, then the arena's photo.
pub const PICKS: u32 = 4;
/// Small faces for those the disc's choice of fighters has no cell for: the fighter's number and the picture's.
pub const FACES: u32 = 20;
/// And the drawn portraits, by the fighter's place in the pak.
pub const DRAWN: u32 = 40;
/// The face in those: the builder puts every head at one place.
const HEAD: [f32; 4] = [0.35, 0.222, 0.333, 0.208];
pub const KAO: [(u32, u32); 7] = [(17, 32), (70, 27), (71, 28), (72, 21), (73, 22), (74, 23), (82, 24)];

/// A cell of the fight's sheets of names, by fighter: the panel whose picture has it, and where.
fn latin(f: &Fighter) -> (&'static str, [f32; 4]) {
    let n = match f.number() {
        90 => 1,
        91..=93 => 83,
        n => n,
    };
    const LATE: [u32; 7] = [71, 72, 73, 74, 82, 83, 84];
    if let Some(row) = LATE.iter().position(|l| *l == n) {
        return ("bt_na2_1p", [0.008, 0.004 + 0.09375 * row as f32, 0.984, 0.086]);
    }
    // Three columns of ten: no number 19, and 70 is the last.
    let k = match n {
        70 => 29,
        20.. => n - 2,
        _ => n.saturating_sub(1),
    };
    ("bt_na1_1p", [0.002 + 0.28125 * (k / 10) as f32, 0.004 + 0.09375 * (k % 10) as f32, 0.277, 0.086])
}
/// The same in the choice of fighters' sheet, which has only its own.
fn kanji(f: &Fighter) -> Option<[f32; 4]> {
    const NAMES: [u32; 29] =
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 17, 18, 21, 22, 25, 26, 27, 30, 70, 71, 72, 73, 74, 82, 83, 84];
    let k = NAMES.iter().position(|n| *n == f.number())?;
    Some(two_columns(k))
}
fn two_columns(k: usize) -> [f32; 4] {
    [0.004 + 0.5 * (k / 16) as f32, 0.002 + 0.0625 * (k % 16) as f32, 0.492, 0.059]
}
/// An arena's cell in the stage scene's sheet of names.
fn place(ring: u32) -> Option<[f32; 4]> {
    const NAMES: [u32; 23] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16, 17, 18, 19, 22, 26, 27, 29, 30];
    NAMES.iter().position(|n| *n == ring).map(two_columns)
}
/// The fires are films of 4 x 4 pictures.
fn burn(l: &mut Look, clock: u32) {
    let k = clock / 4 % 16;
    l.from[0] += 0.25 * (k % 4) as f32;
    l.from[1] += 0.25 * (k / 4) as f32;
}
fn pulse(clock: u32) -> u8 {
    (150. + 105. * (clock as f32 * 0.09).sin()) as u8
}
/// Buttons of a console's pad: this one's keys are written instead.
fn console(name: &str) -> bool {
    ["bo01", "bo02", "bo03", "bu_maru", "bu_t_ketei", "stsl_bo01", "stsl_bo02", "pos_an"].contains(&name)
        || name.starts_with("bose0")
}
fn hint(c: &mut Canvas, text: &str) {
    c.text([0., -22.6], 1.35, text, WHITE, Align::Center);
}

pub fn draw(g: &mut Garouden, size: [f32; 2]) -> Result<Vec<Draw>> {
    let mut c = Canvas::new(size);
    if !matches!(g.page, Page::Battle | Page::Gallery) {
        c.rect(c.all(), [0, 0, 0, 255]);
    }
    match g.page {
        Page::Title | Page::Menu => title(&mut c, g)?,
        Page::Rival => {
            select(&mut c, g)?;
            rival(&mut c, g);
        }
        Page::Select => select(&mut c, g)?,
        Page::Arena => arena(&mut c, g)?,
        Page::Loading => {
            if g.course == Course::Survival {
                c.text([0., 3.], 3., &format!("FIGHT {}", g.beaten + 1), GOLD, Align::Center);
                c.text([0., -1.], 2., g.fighter(1).name(), WHITE, Align::Center);
            }
            c.text([0., -18.], 1.8, "NOW LOADING", FAINT, Align::Center);
        }
        Page::Battle => battle(&mut c, g)?,
        Page::Gallery => gallery(&mut c, g),
        Page::Options => options(&mut c, g)?,
        Page::Online => lobby(&mut c, g)?,
    }
    if g.online.stalled > 30 {
        c.text([0., 8.], 1.8, "WAITING FOR THE OTHER PLAYERS", GOLD, Align::Center);
    }
    Ok(c.list)
}

fn title(c: &mut Canvas, g: &mut Garouden) -> Result<()> {
    let (clock, row) = (g.clock, g.row);
    let secs = |ticks: u32| ticks as f32 / 60.;
    let name;
    let clips: Vec<(&str, f32)> = if g.page == Page::Title {
        let t = secs(clock);
        if t < 1.58 { vec![("m1in", t)] } else { vec![("m1_pust_lp", (t - 1.58) % 2.57)] }
    } else {
        // Going up has motions of its own.
        let up = (g.before + 5) % 6 == row && g.before != row;
        name = if up { format!("m2_sel{}_{}", g.before + 1, row + 1) } else { format!("m2_sel{}", row + 1) };
        let t = secs(clock - g.moved.min(clock));
        let start = if g.moved == 0 { 1. } else { 0. };
        let mut clips = vec![("m1_m2", secs(clock).min(1.).max(1. - start))];
        if t >= start {
            clips.push((&name, (t - start).min(0.42)));
        }
        clips
    };
    let menu = g.page == Page::Menu;
    g.screens.title.draw(c, &clips, |name, l| match name {
        "bg_fire" => burn(l, clock),
        "pres_sta_g" => l.tint[3] = pulse(clock),
        "press_start" => l.shown = !menu,
        _ if console(name) => l.shown = false,
        // The words' glow, by their row.
        _ => {
            if let Some(n) = name.strip_prefix('g').and_then(|n| n.parse::<usize>().ok()) {
                l.shown = n == row + 1;
                l.tint[3] = pulse(clock);
            }
        }
    })?;
    c.sides();
    hint(c, if menu { "UP / DOWN  Choose     J  Enter     ESC  Back" } else { "ENTER  Start     ESC  Quit" });
    if !g.note.is_empty() {
        c.rect([-20., 1.6, 40., 3.6], SHADE);
        c.text([0., -0.2], 1.7, g.note, GOLD, Align::Center);
    }
    Ok(())
}

fn select(c: &mut Canvas, g: &mut Garouden) -> Result<()> {
    let clock = g.clock;
    let alone = matches!(g.course, Course::Survival | Course::Gallery);
    let group = g.count() > 2 && g.page == Page::Select;
    // It has come in with the versus window before.
    let come = g.page == Page::Rival || alone || g.course == Course::Training;
    let time = if come { (clock as f32 / 60.).min(SELECT_IN) } else { SELECT_IN };
    let mut clips = vec![("c1s1", time)];
    let played = g.score[0] + g.score[1] > 0 && g.page == Page::Select && !group;
    if played {
        let who = [("c3s1", 0.5), ("c3s2", 0.5), ("c3s3", 0.5)];
        clips.push(
            who[match g.course {
                Course::Two => 1,
                Course::Machines => 2,
                _ => 0,
            }],
        );
    }
    if g.page == Page::Select && !group {
        // The mark of who has chosen.
        clips.extend([("c5s1", 0.5), ("c5s2", 0.5)].into_iter().zip(g.locked).filter(|x| x.1).map(|x| x.0));
    }
    let side = g.side(0).or_else(|| (1..4).find_map(|p| g.side(p))).unwrap_or(0);
    let page = g.order.iter().position(|i| *i == g.picks[side].id).unwrap_or(0) / (2 * ROW);
    let names = [0, 1].map(|i| kanji(g.fighter(i)));
    let has = [0, 1].map(|i| g.shown[i].is_some());
    let hold = g.page == Page::Rival;
    let score = g.score;
    let beside = 32. * (c.more.x - 1.);
    g.screens.select.draw(c, &clips, |name, l| {
        let right = name.ends_with("2p") || name.ends_with("na02");
        let of = usize::from(right);
        match name {
            "bgita01" | "pt_fir01" | "m_kt01b" | "m_kt02b" => burn(l, clock),
            "chr_1p" | "chr_2p" => {
                l.texture = PICKS + of as u32;
                l.shown = has[of] && !hold && !group && !(alone && right);
                // To the window's edges.
                l.by.x = beside * if right { 1. } else { -1. };
            }
            "chs_na01" | "chs_na02" => {
                l.shown = names[of].is_some() && !hold && !group && !(alone && right);
                l.from = names[of].unwrap_or(l.from);
            }
            "cr_bg1p" | "cr_bg2p" | "chr_ne1p" | "chr_ne2p" => l.shown = !group && !(alone && right),
            "taiketu" | "taiketu01" => l.shown = !group && !alone && !played && !hold,
            "win_cn01" | "win_cn02" | "win_cn03" | "win_cn04" => {
                let n = score[usize::from(matches!(name, "win_cn03" | "win_cn04"))];
                let tens = matches!(name, "win_cn01" | "win_cn04");
                l.from[0] += 0.0625 * (if tens { n / 10 } else { n } % 10) as f32;
            }
            "chr_pika" => l.shown = false,
            _ if name.starts_with("chr_a") => l.shown = page == 0,
            _ if name.starts_with("chr_cas") || console(name) => l.shown = false,
            _ => {}
        }
    })?;
    if time < SELECT_IN || hold {
        return Ok(());
    }

    let cells: Vec<[f32; 4]> =
        (1..=2 * ROW).filter_map(|k| g.screens.select.places.get(&format!("chr_a{k:02}")).copied()).collect();
    if page > 0 {
        for (at, &i) in cells.iter().zip(g.order.iter().skip(page * 2 * ROW)) {
            let f = &g.index.fighters[i];
            c.rect(*at, [32, 26, 26, 255]);
            if let Some(k) = KAO.iter().position(|k| k.0 == f.number()) {
                let [x, y, w, h] = *at;
                // The faces are in the upper half of their pictures, and wider than a cell.
                c.image(FACES + k as u32, [x + 0.2, y - 0.2, w - 0.4, h - 0.4], [0.2, 0., 0.4, 0.5], [255; 4]);
            } else if g.drawn.contains(&i) {
                let [x, y, w, h] = *at;
                c.rect(*at, [96, 74, 60, 255]);
                c.image(DRAWN + i as u32, [x + 0.2, y - 0.2, w - 0.4, h - 0.4], HEAD, [255; 4]);
            }
            c.frame(*at, 0.25, [222, 170, 92, 255]);
        }
    }
    let marks = g.screens.select.texture("chr_cas01");
    for i in (0..g.chosen()).rev() {
        let machine = i >= g.humans;
        // The computer's shows while the first player moves it.
        if machine && !g.locked[i] && g.side(0) != Some(i) {
            continue;
        }
        let at = g.order.iter().position(|k| *k == g.picks[i].id).unwrap_or(0);
        let Some([x, y, w, h]) = cells.get(at % (2 * ROW)).copied().filter(|_| at / (2 * ROW) == page) else {
            continue;
        };
        let at = [x - 0.2, y + 0.2, w + 0.4, h + 0.4];
        let tint = if g.locked[i] || !(clock / 8).is_multiple_of(4) { [255; 4] } else { [150, 150, 150, 255] };
        if machine || i < 2 {
            let from = [0.004 + 0.1797 * if machine { 2. } else { i as f32 }, 0.289, 0.172, 0.438];
            c.image(marks, at, from, tint);
        } else {
            c.frame(at, 0.4, COLORS[i]);
            c.text([x + w / 2., y - h + 0.8], 1.3, &format!("{}P", i + 1), COLORS[i], Align::Center);
        }
    }
    for i in 0..g.chosen() {
        let (f, pick) = (g.fighter(i), g.picks[i]);
        let costume = f.costumes.get(pick.costume).map_or(String::new(), |s| s.to_uppercase());
        if !group {
            let x = [-19.6, 19.6][i];
            let color = if g.side(0) == Some(i) { GOLD } else { WHITE };
            // In the place of the disc's name, where it has none.
            let (at, size) = if names[i].is_some() { ([x, -0.7], 1.35) } else { ([x * 0.86, -4.7], 1.5) };
            c.text(at, size, f.name(), color, Align::Center);
            c.text([x, -2.1], 1.05, &costume, WHITE, Align::Center);
            continue;
        }
        // Four side by side, a team's two together.
        let x = -23.4 + 15.6 * i as f32;
        let team = if g.course == Course::Teams { COLORS[i / 2] } else { COLORS[i] };
        c.rect([x - 7., 17., 14., 19.4], SHADE);
        if g.shown[i].is_some() {
            // Down to the hip.
            c.image(PICKS + i as u32, [x - 6.6, 16.8, 13.2, 15.8], [0., 0.2, 1., 0.6], [255; 4]);
        }
        c.frame([x - 7., 17., 14., 19.4], 0.25, if g.locked[i] { GOLD } else { team });
        let who = if i < g.humans { format!("{}P", i + 1) } else { "CPU".into() };
        c.text([x - 6.4, 15.7], 1.6, &who, team, Align::Left);
        c.text([x, 0.1], 1.15, f.name(), WHITE, Align::Center);
        c.text([x, -1.3], 0.95, &costume, FAINT, Align::Center);
    }
    if group && g.course == Course::Teams {
        c.text([0., 8.], 2.4, "VS", GOLD, Align::Center);
    }
    hint(c, "ARROWS  Fighter     K  Costume     J  Choose     ESC  Back");
    Ok(())
}

/// The versus window, in the letters of the disc's.
fn rival(c: &mut Canvas, g: &Garouden) {
    let sheet = g.screens.select.texture("cs_km01");
    let open = (g.clock as f32 / 60. - SELECT_IN + 0.4).clamp(0., 0.2) * 5.;
    let rows = RIVALS.len() + 1;
    let (top, high) = (12.4, 2.2 * rows as f32 + 1.4);
    c.rect([-11., top - high / 2. * (1. - open), 22., high * open], [12, 10, 10, 225]);
    c.rect([-11., top - high / 2. * (1. - open), 22., 0.2], [252, 182, 0, 255]);
    c.rect([-11., top - high / 2. * (1. + open), 22., 0.2], [252, 182, 0, 255]);
    if open < 1. {
        return;
    }
    for i in 0..rows {
        let (y, on) = (top - 1.8 - 2.2 * i as f32, i == g.rival);
        if on {
            c.rect([-10.6, y + 1.05, 21.2, 2.1], [150, 30, 18, 220]);
        }
        let tint = if on { [255; 4] } else { FAINT };
        // The first four are on the sheet: left, top and width in it.
        const SHEET: [[f32; 3]; 4] =
            [[0.004, 0.758, 0.18], [0.004, 0.883, 0.18], [0.191, 0.758, 0.368], [0.566, 0.758, 0.243]];
        if let Some([u, v, w]) = SHEET.get(i) {
            let wide = w * 27.;
            c.image(sheet, [-wide / 2., y + 0.85, wide, 1.6], [*u, *v, *w, 0.109], tint);
            continue;
        }
        let name = RIVALS.get(i).map_or("ONLINE", |r| r.1);
        let players = g.humans.clamp(1, 4);
        let group = matches!(RIVALS.get(i), Some((Course::Teams | Course::Free, _)));
        let more = if group { format!("{name}   < {players}P >") } else { name.into() };
        c.text([0., y], 1.6, &more, tint, Align::Center);
    }
    hint(c, "UP / DOWN  Choose     LEFT / RIGHT  Players     J  Enter     ESC  Back");
}

fn arena(c: &mut Canvas, g: &mut Garouden) -> Result<()> {
    const SHOWN: usize = 9;
    let (clock, count) = (g.clock, g.index.arenas.len());
    let first = g.arena.saturating_sub(SHOWN / 2).min(count - SHOWN);
    let rings: Vec<u32> = g.index.arenas.iter().map(|a| a.number()).collect();
    let row = (g.arena - first) as f32;
    let photo = g.shown[4].is_some();
    g.screens.stage.draw(c, &[], |name, l| match name {
        "bgita01" => burn(l, clock),
        "gr_tian01" => l.shown = false, // the way out to black
        "stg_g01" => (l.texture, l.shown) = (PICKS + 4, photo),
        "sts_caso01" => (l.by.y, l.reach) = (-3. * row, true),
        "ber_stsl01" | "stsl_waku02" => l.reach = true,
        _ if console(name) => l.shown = false,
        _ => {
            if let Some(k) = name.strip_prefix("stsi_ko").and_then(|n| n.parse::<usize>().ok()) {
                match place(rings[first + k - 1]) {
                    Some(from) => l.from = from,
                    None => l.shown = false,
                }
            }
        }
    })?;
    for k in (0..SHOWN).filter(|k| place(rings[first + k]).is_none()) {
        let name = g.index.arenas[first + k].about().0;
        c.text([-28.2, 11. - 3. * k as f32], 1.5, name, WHITE, Align::Left);
    }
    c.text([11.5, -12.6], 2., g.index.arenas[g.arena].about().0, WHITE, Align::Center);
    let who = if g.humans > 1 { "The first player chooses     " } else { "" };
    hint(c, &format!("{who}UP / DOWN  Arena     J  Fight     ESC  Back"));
    Ok(())
}

/// One fighter's part of the fight's display.
struct Slot {
    player: usize,
    left: bool,
    /// Above, in the second display that four fighters need.
    top: bool,
}

fn slots(f: &Fight) -> Vec<Slot> {
    let place = |player| match f.rules.mode {
        Mode::Teams => Slot { player, left: player < 2, top: player % 2 == 1 },
        _ => Slot { player, left: player % 2 == 0, top: player > 1 },
    };
    (0..f.players.len()).map(place).collect()
}

/// From untouched to red.
fn sore(taken: i32) -> Color {
    let k = (taken as f32 / 60.).clamp(0., 1.);
    let part = |a: f32| (255. * (1. - a)).max(0.) as u8;
    [255, part(k * 1.1 - 0.2), part(k * 2.2), 235]
}

/// The panels of a fighter's own, by the side they are on.
fn own(name: &str) -> Option<bool> {
    const LEFT: [&str; 13] = [
        "atama01",
        "karada01",
        "ude01",
        "ude02",
        "ashi01",
        "ashi02",
        "waku01a",
        "waku01b",
        "niku_a1p",
        "niku_b1p",
        "bt_na1_1p",
        "bt_og_a1",
        "b_gage_01",
    ];
    const RIGHT: [&str; 13] = [
        "atama02",
        "karada02",
        "ude03",
        "ude04",
        "ashi03",
        "ashi04",
        "waku01a01",
        "waku01b01",
        "niku2p_dmy01",
        "niku2p_dmy02",
        "bt_na1_2p",
        "bt_og_b01",
        "b_gage_02",
    ];
    match name {
        "gjwk_dmy01" => Some(true),
        "gjwk_dmy02" => Some(false),
        _ if LEFT.contains(&name) => Some(true),
        _ => RIGHT.contains(&name).then_some(false),
    }
}
fn dress(name: &str, l: &mut Look, p: &Player, title: (u32, [f32; 4]), left: bool) {
    // A bar empties towards the middle's far side.
    let mut fill = |hp: i32| {
        let part = hp.max(0) as f32 / HP as f32;
        l.size.x = part;
        l.by.x = 7.05 * (1. - part) * if left { -1. } else { 1. };
        l.shown = hp > 0;
    };
    match name {
        "niku_a1p" | "niku2p_dmy01" => fill(p.hp),
        "niku_b1p" | "niku2p_dmy02" => fill(p.trail),
        "bt_na1_1p" | "bt_na1_2p" => (l.texture, l.from) = title,
        "bt_og_a1" | "bt_og_b01" => {
            let level = p.power / LEVEL;
            l.shown = level > 0;
            l.from[0] += 0.125 * level.saturating_sub(1) as f32;
        }
        _ if name.starts_with("atama") => l.tint = sore(p.hurt[0]),
        _ if name.starts_with("karada") => l.tint = sore(p.hurt[1]),
        _ if name.starts_with("ude") => l.tint = sore(p.hurt[2]),
        _ if name.starts_with("ashi") => l.tint = sore(p.hurt[3]),
        _ => {}
    }
}

/// The disc's call for this moment and its seconds.
fn call(f: &Fight) -> Option<(&'static str, f32)> {
    const ROUND: [&str; 5] = ["bt_round1", "bt_round2", "bt_round3", "bt_round4", "bt_round5"];
    let last = f.rules.goal > 1 && f.wins.iter().filter(|w| **w + 1 == f.rules.goal).count() > 1;
    let (name, ticks) = match f.phase {
        Phase::Ready(n) if n < 50 && last => ("bt_f_round", n),
        Phase::Ready(n) if n < 50 => (ROUND[usize::from(f.round.clamp(1, 5) - 1)], n),
        Phase::Ready(n) => ("bt_ready", n - 50),
        Phase::Fight if !f.rules.practice => ("bt_fight", f.since),
        Phase::Over(n) => match f.winner() {
            None => ("bt_drow_j", n),
            Some(_) if f.time == 0 && f.rules.seconds > 0 => ("bt_timeup", n),
            _ => ("bt_finish", n),
        },
        _ => return None,
    };
    (ticks < 53).then_some((name, ticks as f32 / 60.))
}

fn battle(c: &mut Canvas, g: &mut Garouden) -> Result<()> {
    let Some(f) = &g.fight else { return Ok(()) };
    let scene: &mut Screen = &mut g.screens.fight;
    let fighters = &g.index.fighters;
    let slots = slots(f);
    let titles: Vec<(u32, [f32; 4])> = (0..f.players.len())
        .map(|i| {
            let (panel, from) = latin(&fighters[g.picks[i].id]);
            (scene.texture(panel), from)
        })
        .collect();
    let find = |left: bool, top: bool| slots.iter().find(|s| s.left == left && s.top == top).map(|s| s.player);
    let level = |left: bool| find(left, false).map_or(0, |i| f.players[i].power / LEVEL);
    let secs = f.time.div_ceil(60).min(99);
    let endless = f.rules.practice || f.rules.seconds == 0;
    let mut clips = vec![];
    clips.extend(call(f).filter(|_| g.paused.is_none()));
    if let Some(row) = g.paused {
        clips.push(("mbt1", row as f32 / 30.));
    }
    if f.players.len() > 2 {
        // The second display hangs from the top edge.
        let high = 24. * c.more.y + 7.2;
        scene.draw(c, &[], |name, l| {
            let player = own(name).and_then(|left| Some((left, find(left, true)?)));
            l.shown = player.is_some();
            if let Some((left, i)) = player {
                dress(name, l, &f.players[i], titles[i], left);
                l.by.y += high;
            }
        })?;
    }
    let low = 24. * (1. - c.more.y); // at the window's lower edge
    // Whose blows count more is where the mark stands.
    let lead = [true, false].map(|left| find(left, false).map_or(0., |i| f.players[i].power as f32));
    let lead = (lead[0] - lead[1]) / (3 * LEVEL) as f32 * 19.;
    scene.draw(c, &clips, |name, l| {
        if let Some(left) = own(name) {
            if let Some(i) = find(left, false) {
                dress(name, l, &f.players[i], titles[i], left);
            }
            l.by.y += low;
            return;
        }
        match name {
            "time_m01" | "time_m02" => {
                l.shown = !endless;
                l.from[0] += 0.0625 * (if name == "time_m01" { secs / 10 } else { secs % 10 }) as f32;
            }
            "muge_01" => {
                l.shown = endless;
                l.by.y = 33.9;
            }
            "round_m02" => l.from[0] += 0.0625 * f32::from(f.round.clamp(1, 5) - 1),
            "meji_01" => l.by.x = lead,
            // A chain holds each level until its power is there.
            "cc_1p_ch1" | "cc_1p_ch2" | "cc_1p_ch3" => l.shown = level(true) < u32::from(name.as_bytes()[8] - b'0'),
            "cc_2p_ch1" | "cc_2p_ch2" | "cc_2p_ch3" => l.shown = level(false) < u32::from(name.as_bytes()[8] - b'0'),
            "bt_og_a2" | "bt_og_a3" | "bt_og_a02" | "bt_og_a03" | "bt_na2_1p" | "bt_na2_2p" => l.shown = false,
            _ if name.starts_with("niku") => l.shown = false,
            _ if name.starts_with("btt") || name.starts_with("bt_") && name != "bt_ber01" => return,
            _ => {}
        }
        l.by.y += low;
    })?;

    for s in &slots {
        let p = &f.players[s.player];
        let way = if s.left { -1. } else { 1. };
        let y = if s.top { 24. * c.more.y - 7. } else { -13.2 + low };
        for k in 0..f.rules.goal {
            let won = k < f.wins[p.team];
            // A team's rounds stand once.
            if f.rules.goal > 1 && (f.rules.mode != Mode::Teams || !s.top) {
                let x = way * (6. + 1.5 * f32::from(k)) - 0.5;
                c.rect([x, y + 1.6, 1., 0.7], if won { GOLD } else { [60, 50, 48, 220] });
            }
        }
        if p.combo > 1 {
            // Those who took them are on the other side.
            let align = if s.left { Align::Right } else { Align::Left };
            c.text([-way * 29., y + 6.], 2.2, &format!("{} HITS", p.combo), GOLD, align);
        }
    }
    if f.players.len() > 2 || g.online.open {
        for (i, [x, y]) in g.view.heads.iter().enumerate().filter(|(i, _)| f.players[*i].hp > 0) {
            let who = match g.online.seat {
                Some(seat) if seat == i => "YOU".into(),
                _ if i < g.humans => format!("{}P", i + 1),
                _ => "CPU".into(),
            };
            let half = 24. * c.more.y;
            let color = COLORS[if f.rules.mode == Mode::Teams { f.players[i].team } else { i }];
            c.text([x * half, y * half + 0.8], 1.6, &who, color, Align::Center);
        }
    }
    if let (Phase::Over(n), Some(w)) = (f.phase, f.winner())
        && n > 90
        && g.paused.is_none()
    {
        let first = f.players.iter().position(|p| p.team == w).unwrap_or(0);
        let who = match f.rules.mode {
            Mode::Teams => format!("TEAM {}", w + 1),
            _ => fighters[g.picks[first].id].name().into(),
        };
        c.text([0., 3.], 3., &format!("{who} WINS"), GOLD, Align::Center);
    }
    if g.paused.is_some() {
        for (i, name) in ["RETRY", "FIGHTERS SELECT", "MODE SELECT"].iter().enumerate() {
            c.text([15., 3. - 3. * i as f32], 1.1, name, FAINT, Align::Left);
        }
        if g.course == Course::Survival {
            c.text([0., 9.], 2.4, &format!("{} BEATEN", g.beaten), GOLD, Align::Center);
        } else if !f.finished() {
            let help = [
                "U  left punch     I  right punch     J  left kick     K  right kick",
                "Forward or Down with a button: other strikes     U + I: throw, or break one",
                "J + K: secret technique, for one level     Back: guard     Down + Back: low guard",
                "Up / Down: sidestep     When a strike lands, press the next: up to three     ESC  On",
            ];
            c.rect([-32., 20., 64., 12.], SHADE);
            for (i, line) in help.iter().enumerate() {
                c.text([0., 18. - 2.6 * i as f32], 1.35, line, WHITE, Align::Center);
            }
        }
    }
    Ok(())
}

fn gallery(c: &mut Canvas, g: &Garouden) {
    let names = g.view.fighters[0].as_ref().map_or(&[][..], |m| &m.names);
    let [x, y, w, _] = c.all();
    c.rect([x, y, w, 3.4], SHADE);
    c.text([-30., y - 1.7], 1.8, g.fighter(0).name(), GOLD, Align::Left);
    let name = names.get(g.clip).map_or("", |n| n);
    c.text([30., y - 1.7], 1.5, &format!("{name}   {} / {}", g.clip + 1, names.len()), WHITE, Align::Right);
    hint(c, "U / I  Motion     J  Pause     ARROWS  Turn and zoom     ENTER  Back");
}

/// The disc's list, with rows of words: the one that is chosen, then each name and value.
fn list(c: &mut Canvas, g: &mut Garouden, title: &str, on: usize, rows: &[(&str, String)]) -> Result<()> {
    let clock = g.clock;
    g.screens.title.draw(c, &[], |name, l| {
        l.shown = name == "bg_fire";
        l.tint = [110, 110, 110, 255];
        burn(l, clock);
    })?;
    let secs = g.screens.list.secs("p3m1")?;
    g.screens.list.draw(c, &[("p3m1", (clock as f32 / 60.).min(secs * 0.5))], |name, l| {
        if console(name) || matches!(name, "poti03" | "pm_n01" | "pm_ya01" | "bo01") {
            l.shown = false;
        }
    })?;
    c.text([-28., 19.6], 3.2, title, WHITE, Align::Left);
    for (i, (name, value)) in rows.iter().enumerate() {
        let y = 12.1 - 5.8 * i as f32;
        let color = if i == on { GOLD } else { WHITE };
        c.text([-27., y], 1.9, name, color, Align::Left);
        c.text([-8., y], 1.9, value, color, Align::Left);
        if i == on {
            c.text([-29.5, y], 1.9, ">", GOLD, Align::Left);
        }
    }
    Ok(())
}

fn options(c: &mut Canvas, g: &mut Garouden) -> Result<()> {
    let [goal, seconds, level] = g.options;
    let time = match SECONDS[usize::from(seconds)] {
        0 => "NO LIMIT".into(),
        n => format!("{n} SECONDS"),
    };
    let rows = [
        ("ROUNDS TO WIN", goal.to_string()),
        ("ROUND TIME", time),
        ("CPU LEVEL", ["EASY", "NORMAL", "HARD"][usize::from(level)].into()),
    ];
    list(c, g, "OPTIONS", g.option, &rows)?;
    hint(c, "UP / DOWN  Choose     LEFT / RIGHT  Change     ESC  Back");
    Ok(())
}

fn lobby(c: &mut Canvas, g: &mut Garouden) -> Result<()> {
    let o = &g.online;
    let digit = |(i, n): (usize, &u8)| if i == o.digit { format!("[{n}]") } else { format!(" {n} ") };
    let mode = MODES[o.mode].1;
    let rows: [(&str, String); ROWS] = [
        ("MODE", if o.host { mode.into() } else { format!("{mode} (THE HOST DECIDES)") }),
        ("PLAYERS", o.players().to_string()),
        ("ROOM", if o.host { "CREATE" } else { "JOIN" }.into()),
        ("CODE", o.code.iter().enumerate().map(digit).collect()),
        ("SERVER", if o.editing { format!("{}_", o.server) } else { o.server.clone() }),
        (if o.host { "CREATE THE ROOM" } else { "JOIN THE ROOM" }, String::new()),
    ];
    let help = match o.row {
        3 => "LEFT / RIGHT  Digit     U / I  Change it",
        4 if o.editing => "Type the address, then press ENTER",
        4 => "ENTER  Edit the server that all players use",
        5 => "All need the same server, code and players",
        _ => "UP / DOWN  Choose     LEFT / RIGHT  Change     ESC  Back",
    };
    let (row, open) = (o.row, o.open);
    let waiting = format!("WAITING FOR PLAYERS: {} OF {}", o.connected, o.players());
    let help = if o.note.is_empty() { help.to_owned() } else { o.note.clone() };
    list(c, g, "ONLINE", row, if open { &[] } else { &rows })?;
    if open {
        c.text([0., 0.5], 2.2, &waiting, WHITE, Align::Center);
    }
    hint(c, if open { "ESC  Leave" } else { &help });
    Ok(())
}
