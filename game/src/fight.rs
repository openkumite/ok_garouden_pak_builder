//! The fight, 60 ticks a second: made of the disc's motions, with rules of this pak's own.
pub mod guest;

use crate::{
    body,
    moves::{Kit, LEVELS, Level, Motion, Strike},
};
use glam::{Vec2, Vec3};
use kumite_sdk::button::{DOWN, LEFT, RIGHT, UP};
use std::{
    f32::consts::{PI, TAU},
    sync::Arc,
};

pub const HP: i32 = 100;
/// Of a throw.
const SLAM: i32 = 20;
/// Room that is left between two bodies, and how far they make way in a tick.
const ROOM: f32 = 0.03;
const YIELD: f32 = 0.12;
/// Ticks from one motion into the next.
const BLEND: f32 = 7.;
const THROW: u16 = 3; // both punches
const SECRET: u16 = 12; // both kicks
/// The secret technique's gauge has three levels of this much.
pub const LEVEL: u32 = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Duel,
    /// The first two against the others.
    Teams,
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub mode: Mode,
    /// Rounds to win.
    pub goal: u8,
    /// Of a round, 0 without end.
    pub seconds: u32,
    pub practice: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Stand,
    Walk(usize),
    Guard(usize),
    Strike,
    Reach,
    /// Throwing, or thrown.
    Throw(bool),
    Block,
    Hurt,
    Fall,
    /// Face up.
    Down(bool),
    /// From the back.
    Rise(bool),
    Pose,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Swing,
    Hit { side: usize, heavy: bool },
    Block,
    Slam(usize),
    Fight,
    Over,
}

#[derive(Clone, Copy)]
pub struct Impact {
    pub at: Vec2,
    pub height: f32,
    pub age: u32,
    pub blocked: bool,
    pub heavy: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Intro,
    Ready(u32),
    Fight,
    Over(u32),
}

#[derive(Clone)]
pub struct Player {
    pub act: Act,
    pub motion: Motion,
    pub tick: u32,
    /// Counts the motions, to blend each into the next.
    pub serial: u32,
    pub base: Vec2,
    pub turn: f32,
    /// How they stood when this motion started, and how far they were pushed since.
    from: Option<body::Pose>,
    pub pushed: Vec2,
    pub hp: i32,
    /// Where the health bar was, falling to `hp`.
    pub trail: i32,
    /// Hits taken in a row.
    pub combo: u32,
    struck: bool,
    chain: u32,
    held: u16,
    /// The attack buttons last pressed, what was held then, and how long ago.
    press: Option<(u16, u16, u32)>,
    throw: usize,
    pub team: usize,
    /// Who they look at, and the other of a throw.
    foe: usize,
    pair: usize,
    /// Their foe is on the screen's right.
    pub right: bool,
    /// Ticks since they touched their foe, and how far apart they were then.
    touch: u32,
    near: f32,
    /// Fills the secret technique's gauge.
    pub power: u32,
    secret: bool,
    /// Taken by the head, the body, the arms and the legs.
    pub hurt: [i32; 4],
}

/// A place in the space of a fighter's motion, in the arena.
pub fn turned(v: Vec2, turn: f32) -> Vec2 {
    let (s, c) = turn.sin_cos();
    Vec2::new(v.x * c + v.y * s, v.y * c - v.x * s)
}
fn towards(v: Vec2) -> f32 {
    v.x.atan2(v.y)
}
fn around(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// A left hook lands on the right side of who faces it.
fn side(s: &Strike) -> usize {
    if s.hook { 2 - s.limb % 2 } else { 0 }
}
/// `combo`: hits taken in a row, with this one.
fn damage(s: &Strike, counter: bool, combo: u32, secret: bool) -> i32 {
    s.damage() * if counter { 13 } else { 10 } * (12 - 2 * combo.min(4) as i32) / 100 * if secret { 2 } else { 1 }
}
/// The ticks of a motion that are played.
fn lasts(act: Act, motion: &Motion) -> u32 {
    motion.ticks.min(match act {
        Act::Block => 30,
        Act::Hurt if motion.ticks < 60 => 40,
        _ => u32::MAX,
    })
}

impl Player {
    fn new(at: Vec2, turn: f32, stand: &Motion, team: usize) -> Self {
        let base = at - turned(stand.root(0), turn);
        Self {
            act: Act::Stand,
            motion: stand.clone(),
            tick: 0,
            serial: 0,
            base,
            turn,
            from: None,
            pushed: Vec2::ZERO,
            hp: HP,
            trail: HP,
            combo: 0,
            struck: false,
            chain: 0,
            held: 0,
            press: None,
            throw: 0,
            team,
            foe: 0,
            pair: 0,
            right: false,
            touch: u32::MAX,
            near: 0.,
            power: 0,
            secret: false,
            hurt: [0; 4],
        }
    }
    pub fn pos(&self) -> Vec2 {
        self.base + turned(self.motion.root(self.tick), self.turn)
    }
    /// How much of this motion is seen, the rest is the last one.
    pub fn mix(&self) -> f32 {
        ((self.tick as f32 + 1.) / BLEND).min(1.)
    }
    fn push(&mut self, by: Vec2) {
        self.base += by;
        self.pushed += by;
    }
    /// Their joints in the arena, as they are seen.
    pub fn body(&self) -> Option<body::Pose> {
        let place = |v: &Vec3| {
            let at = self.base + turned(Vec2::new(v.x, v.z), self.turn);
            Vec3::new(at.x, v.y, at.y)
        };
        let mut pose = self.motion.body(self.tick)?.each_ref().map(place);
        if let Some(from) = &self.from {
            let pushed = Vec3::new(self.pushed.x, 0., self.pushed.y);
            pose.iter_mut().zip(from).for_each(|(p, from)| *p = (*from + pushed).lerp(*p, self.mix()));
        }
        Some(pose)
    }
    fn free(&self) -> bool {
        matches!(self.act, Act::Stand | Act::Walk(_) | Act::Guard(_))
    }
    /// Starts a motion where the last one left off.
    fn go(&mut self, act: Act, motion: &Motion, turn: f32) {
        let at = self.pos();
        self.enter(act, motion, at - turned(motion.root(0), turn), turn);
    }
    fn enter(&mut self, act: Act, motion: &Motion, base: Vec2, turn: f32) {
        (self.from, self.pushed) = (self.body(), Vec2::ZERO);
        (self.act, self.motion, self.base, self.turn) = (act, motion.clone(), base, turn);
        self.tick = 0;
        (self.struck, self.secret) = (false, false);
        self.serial += 1;
    }
    fn read(&mut self, pad: u16) {
        let new = pad & !self.held & 15;
        self.press =
            if new != 0 { Some((new, pad, 0)) } else { self.press.map(|(b, h, n)| (b, h, n + 1)).filter(|x| x.2 < 12) };
        self.held = pad;
        self.trail = (self.trail - 1).max(self.hp);
    }
    /// Turns on the spot.
    fn face(&mut self, turn: f32, most: f32) {
        let at = self.pos();
        self.turn += around(turn - self.turn).clamp(-most, most);
        self.base += at - self.pos();
    }
    /// How soon this strike lands, if it still can.
    pub fn threat(&self) -> Option<(Level, u32)> {
        let s = self.motion.strike.filter(|_| self.act == Act::Strike && !self.struck)?;
        (self.tick <= s.tick + 4).then(|| (s.level(), s.tick.saturating_sub(self.tick)))
    }
    /// Where the head comes to lie from the hip, as far as they are down.
    fn head(&self) -> Vec2 {
        let done = self.tick as f32 / self.motion.ticks.max(1) as f32;
        let (back, turn, down) = match (self.act, self.motion.lying) {
            (Act::Fall, Some(l)) => (l.back, l.turn, done),
            (Act::Down(back), _) => (back, 0., 1.),
            (Act::Rise(back), _) => (back, 0., 1. - done),
            _ => return Vec2::ZERO,
        };
        turned(Vec2::Y, self.turn + turn) * if back { -0.75 } else { 0.75 } * down.clamp(0., 1.)
    }
    fn open(&self) -> bool {
        !matches!(self.act, Act::Fall | Act::Down(_) | Act::Rise(_) | Act::Throw(_) | Act::Pose)
    }
}

/// Nearest place where a fighter can stand: inside of the first outline and outside of the others.
pub fn keep(walls: &[Vec<[f32; 2]>], mut p: Vec2) -> Vec2 {
    const ROOM: f32 = 0.35;
    for (i, shape) in walls.iter().enumerate().rev() {
        let (mut near, mut inside) = (Vec2::splat(1e9), false);
        for (k, a) in shape.iter().enumerate() {
            let (a, b) = (Vec2::from(*a), Vec2::from(shape[(k + 1) % shape.len()]));
            let along = b - a;
            let q = a + along * ((p - a).dot(along) / along.length_squared().max(1e-9)).clamp(0., 1.);
            if q.distance_squared(p) < near.distance_squared(p) {
                near = q;
            }
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * along.x / along.y {
                inside = !inside;
            }
        }
        let right = inside == (i == 0);
        if !right || near.distance(p) < ROOM {
            let out = (p - near).normalize_or(-near.normalize_or(Vec2::X));
            p = near + if right { out } else { -out } * ROOM;
        }
    }
    p
}

/// Where a round starts: the middle, or a place beside it with nothing in it.
pub fn middle(walls: &[Vec<[f32; 2]>]) -> Vec2 {
    let places = [[0., 0.], [0., 2.8], [0., -2.8], [2.8, 0.], [-2.8, 0.]].map(Vec2::from);
    let clear = |c: &Vec2| [-1.1, 0., 1.1].iter().all(|x| keep(walls, *c + Vec2::X * *x) == *c + Vec2::X * *x);
    places.into_iter().find(clear).unwrap_or_default()
}

#[derive(Clone)]
pub struct Fight {
    pub players: Vec<Player>,
    pub kits: Vec<Arc<Kit>>,
    pub rules: Rules,
    /// The screen's right on the floor.
    pub right: Vec2,
    /// The outline a fighter stays inside of, then what stands in it.
    walls: Vec<Vec<[f32; 2]>>,
    /// Where a round starts.
    centre: Vec2,
    /// By team.
    pub wins: Vec<u8>,
    pub round: u8,
    pub time: u32,
    pub phase: Phase,
    pub impact: Option<Impact>,
    pub events: Vec<Event>,
    pub ticks: u32,
    /// Ticks since the round's fight began.
    pub since: u32,
    stop: u32,
}

impl Fight {
    pub fn new(rules: Rules, kits: Vec<Arc<Kit>>, walls: Vec<Vec<[f32; 2]>>) -> Self {
        let team = |i: usize| if rules.mode == Mode::Teams { i / 2 } else { i };
        let players: Vec<_> =
            kits.iter().enumerate().map(|(i, k)| Player::new(Vec2::ZERO, 0., &k.stand, team(i))).collect();
        let mut f = Self {
            wins: vec![0; players.last().map_or(0, |p| p.team + 1)],
            players,
            kits,
            rules,
            right: Vec2::X,
            walls,
            centre: Vec2::ZERO,
            round: 0,
            time: 0,
            phase: Phase::Intro,
            impact: None,
            events: vec![],
            ticks: 0,
            since: 0,
            stop: 0,
        };
        f.centre = middle(&f.walls);
        f.start();
        for (p, kit) in f.players.iter_mut().zip(&f.kits).filter(|_| !rules.practice) {
            // The walk-on ends where the fight starts.
            let base = p.pos() - turned(kit.intro.root(kit.intro.ticks), p.turn);
            p.enter(Act::Pose, &kit.intro, base, p.turn);
        }
        f.phase = if rules.practice { Phase::Fight } else { Phase::Intro };
        f
    }
    fn start(&mut self) {
        self.round += 1;
        self.time = self.rules.seconds * 60;
        self.since = 0;
        self.right = Vec2::X;
        for i in 0..self.players.len() {
            let [x, z] = match self.rules.mode {
                Mode::Duel => [[-1.1, 0.], [1.1, 0.]][i % 2],
                Mode::Teams => [[-1.2, 0.7], [-1.2, -0.7], [1.2, 0.7], [1.2, -0.7]][i % 4],
                Mode::Free => [[-1.3, 0.6], [1.3, 0.6], [-0.7, -0.9], [0.7, -0.9]][i % 4],
            };
            let at = self.keep(self.centre + Vec2::new(x, z));
            let (team, power) = (self.players[i].team, self.players[i].power);
            self.players[i] = Player::new(at, 0., &self.kits[i].stand, team);
            (self.players[i].right, self.players[i].power) = (x < 0., power);
        }
        for i in 0..self.players.len() {
            let (p, turn) = (&self.players[i], self.foe_way(i));
            let at = p.pos();
            self.players[i].turn = turn;
            self.players[i].base = at - turned(self.kits[i].stand.root(0), turn);
        }
        self.phase = Phase::Ready(0);
    }
    /// The best team, by health, if one is.
    pub fn winner(&self) -> Option<usize> {
        let health = |t: usize| self.players.iter().filter(|p| p.team == t).map(|p| p.hp).sum::<i32>();
        let best = (0..self.wins.len()).max_by_key(|t| health(*t))?;
        (0..self.wins.len()).all(|t| t == best || health(t) < health(best)).then_some(best)
    }
    /// The team that won the match.
    pub fn champion(&self) -> Option<usize> {
        self.wins.iter().position(|w| *w >= self.rules.goal)
    }
    pub fn finished(&self) -> bool {
        self.champion().is_some()
    }
    fn alive(&self) -> usize {
        (0..self.wins.len()).filter(|t| self.players.iter().any(|p| p.team == *t && p.hp > 0)).count()
    }
    /// Who this one fights: the same as before unless another is clearly nearer.
    pub fn foe(&self, i: usize) -> usize {
        let p = &self.players[i];
        let far = |j: &usize| self.players[*j].pos().distance(p.pos()) - if *j == p.foe { 0.7 } else { 0. };
        let foes = (0..self.players.len()).filter(|j| self.players[*j].team != p.team);
        let near = |up: bool| {
            let foes = foes.clone().filter(move |j| !up || self.players[*j].hp > 0);
            foes.min_by(|a, b| far(a).total_cmp(&far(b)))
        };
        near(true).or_else(|| near(false)).unwrap_or(i)
    }
    fn foe_way(&self, i: usize) -> f32 {
        let way = self.players[self.foe(i)].pos() - self.players[i].pos();
        if way == Vec2::ZERO { self.players[i].turn } else { towards(way) }
    }
    pub fn gap(&self, i: usize) -> f32 {
        self.players[i].pos().distance(self.players[self.foe(i)].pos())
    }
    /// The same on all computers of an online match, or it has gone apart.
    pub fn hash(&self) -> u32 {
        self.players.iter().fold(self.ticks, |h, p| {
            let state = [p.base.x.to_bits(), p.base.y.to_bits(), p.turn.to_bits(), p.hp as u32, p.tick, p.serial];
            state.into_iter().fold(h, |h, v| (h ^ v).wrapping_mul(0x0100_0193))
        })
    }

    fn keep(&self, p: Vec2) -> Vec2 {
        keep(&self.walls, p)
    }

    fn fade(&mut self) {
        self.impact = self.impact.map(|i| Impact { age: i.age + 1, ..i }).filter(|i| i.age < 16);
    }
    pub fn tick(&mut self, pads: [u16; 4]) {
        self.ticks += 1;
        self.fade();
        self.players.iter_mut().zip(pads).for_each(|(p, pad)| p.read(pad));
        if self.stop > 0 {
            self.stop -= 1;
            // Held in the blow, but not inside each other.
            self.apart();
            return;
        }
        match self.phase {
            Phase::Intro => {
                if self.players.iter().any(|p| p.press.is_some()) || self.players.iter().all(|p| p.act != Act::Pose) {
                    self.players.iter_mut().for_each(|p| p.press = None);
                    self.round = 0;
                    self.start();
                }
            }
            Phase::Ready(n) => {
                self.phase = if n >= 100 { Phase::Fight } else { Phase::Ready(n + 1) };
                if n == 60 {
                    self.events.push(Event::Fight);
                }
            }
            Phase::Fight => {
                self.since += 1;
                self.time = self.time.saturating_sub(1);
                if self.rules.mode == Mode::Duel {
                    self.right = (self.players[1].pos() - self.players[0].pos()).normalize_or(self.right);
                }
                for i in 0..self.players.len() {
                    self.control(i);
                }
            }
            Phase::Over(n) => {
                self.phase = Phase::Over(n + 1);
                let w = self.winner();
                for (p, kit) in self.players.iter_mut().zip(&self.kits) {
                    if n >= 70 && w == Some(p.team) && p.hp > 0 && p.free() {
                        p.go(Act::Pose, &kit.win, p.turn);
                    }
                }
                if n >= 260 && !self.finished() {
                    self.start();
                }
            }
        }
        (0..self.players.len()).for_each(|i| self.advance(i));
        if self.phase == Phase::Fight {
            self.contacts();
            if self.alive() < 2 || self.time == 0 && self.rules.seconds > 0 && !self.rules.practice {
                self.phase = Phase::Over(0);
                self.events.push(Event::Over);
                match self.winner() {
                    Some(w) => self.wins[w] += 1,
                    None => self.wins.iter_mut().for_each(|w| *w += 1),
                }
                if self.wins.iter().filter(|w| **w >= self.rules.goal).count() > 1 {
                    // All down in the last round: one more.
                    self.wins.iter_mut().for_each(|w| *w = (*w).min(self.rules.goal - 1));
                }
                for (p, kit) in self.players.iter_mut().zip(&self.kits) {
                    if p.free() {
                        p.go(Act::Stand, &kit.stand, p.turn);
                    }
                }
            }
        }
        self.apart();
    }

    fn control(&mut self, i: usize) {
        let (gap, j, turn) = (self.gap(i), self.foe(i), self.foe_way(i));
        let foe = &self.players[j];
        let aside = (foe.pos() - self.players[i].pos()).dot(self.right);
        let threat = foe.threat().is_some() && gap < 2.8;
        let (p, kit) = (&mut self.players[i], &self.kits[i]);
        p.foe = j;
        if aside.abs() > 0.25 {
            p.right = aside > 0.; // one behind the other on the screen: as before
        }
        let (ahead, back) = if p.right { (RIGHT, LEFT) } else { (LEFT, RIGHT) };
        if p.hp <= 0 {
            return;
        }
        if p.free() || p.act == Act::Strike && p.tick < 8 {
            p.face(turn, 0.15);
        }
        if p.free() {
            (p.combo, p.chain) = (0, 0);
        }
        if let Some((new, pad, _)) = p.press {
            let way = if pad & DOWN != 0 { 2 } else { usize::from(pad & ahead != 0) };
            if pad & THROW == THROW {
                if p.free() || p.act == Act::Strike && p.tick < 6 {
                    p.go(Act::Reach, &kit.reach, turn);
                    (p.throw, p.press) = (way, None);
                }
            } else if pad & SECRET == SECRET && p.power >= LEVEL && (p.free() || p.act == Act::Strike && p.tick < 6) {
                p.go(Act::Strike, kit.secret(), turn);
                (p.power, p.press, p.secret, p.chain) = (p.power - LEVEL, None, true, 3);
                self.events.push(Event::Swing);
            } else {
                let next = p.act == Act::Strike
                    && p.struck
                    && p.chain < 3
                    && p.motion.strike.is_some_and(|s| p.tick >= s.tick + 5);
                if p.free() || next {
                    let button = new.trailing_zeros().min(3) as usize;
                    p.go(Act::Strike, &kit.strikes[button][way], turn);
                    p.chain += 1;
                    p.press = None;
                    self.events.push(Event::Swing);
                }
            }
            return;
        }
        if !p.free() {
            return;
        }
        let pad = p.held;
        // The camera sees the right side of who looks right.
        let side = if p.right { [2, 3] } else { [3, 2] };
        let (act, motion) = match pad {
            _ if pad & back != 0 && pad & DOWN != 0 => (Act::Guard(1), &kit.guard[1]),
            _ if pad & back != 0 && threat => (Act::Guard(0), &kit.guard[0]),
            _ if pad & back != 0 => (Act::Walk(1), &kit.walk[1]),
            _ if pad & ahead != 0 && (p.touch > 30 || gap > p.near + 0.25) => (Act::Walk(0), &kit.walk[0]),
            _ if pad & UP != 0 => (Act::Walk(side[0]), &kit.walk[side[0]]),
            _ if pad & DOWN != 0 => (Act::Walk(side[1]), &kit.walk[side[1]]),
            _ => (Act::Stand, &kit.stand),
        };
        if act != p.act {
            p.go(act, motion, p.turn);
        }
    }

    /// Moves a motion on a tick, and to the next where it ends.
    fn advance(&mut self, i: usize) {
        let turn = self.foe_way(i);
        let (p, kit) = (&mut self.players[i], &self.kits[i]);
        p.tick += 1;
        p.from = p.from.filter(|_| p.mix() < 1.);
        if p.act == Act::Throw(false) && p.tick == p.motion.ticks * 3 / 5 {
            p.hp = (p.hp - SLAM).max(if self.phase == Phase::Fight { 0 } else { p.hp.min(1) });
            p.hurt[1] += SLAM;
            self.events.push(Event::Slam(i));
        }
        let rise = p.hp > 0 && matches!(p.act, Act::Down(_)) && (p.press.is_some() && p.tick > 14 || p.tick > 45);
        if p.tick < lasts(p.act, &p.motion) && !rise {
            return;
        }
        match (p.act, p.motion.lying) {
            (Act::Stand | Act::Walk(_) | Act::Guard(_), _) => {
                p.base = p.pos() - turned(p.motion.root(0), p.turn);
                p.tick = 0;
            }
            (Act::Fall | Act::Throw(false), Some(l)) => {
                p.go(Act::Down(l.back), &kit.down[usize::from(!l.back)], p.turn + l.turn);
            }
            (Act::Down(back), _) if rise => {
                p.go(Act::Rise(back), &kit.rise[usize::from(!back)], p.turn);
                p.press = None;
            }
            (Act::Down(_), _) => p.tick = p.tick.min(p.motion.ticks),
            (Act::Pose, _) if matches!(self.phase, Phase::Over(_)) => p.tick = p.motion.ticks,
            _ => {
                // The side a clip ends on may be the other one: a thrower faces their victim again.
                let turn = if matches!(p.act, Act::Rise(_) | Act::Throw(_)) { turn } else { p.turn };
                p.go(Act::Stand, &kit.stand, turn);
                (p.combo, p.chain) = (0, 0);
            }
        }
    }

    fn contacts(&mut self) {
        let at: Vec<Vec2> = self.players.iter().map(Player::pos).collect();
        let all = 0..self.players.len();
        // The nearest one in the way, who need not be the one they look at.
        let lands = all.clone().map(|i| {
            let p = &self.players[i];
            let s = p.motion.strike?;
            // Big fighters touch before the short blows would reach.
            let far = if p.act == Act::Reach { 1.3 } else { s.reach + 0.32 };
            let far = if p.touch < 60 { far.max(p.near + 0.35) } else { far };
            let due = p.tick + 2 >= s.tick && p.tick <= s.tick + 4;
            if !matches!(p.act, Act::Strike | Act::Reach) || p.struck || !due {
                return None;
            }
            let met = all.clone().filter(|&j| {
                let (foe, way) = (&self.players[j], at[j] - at[i]);
                foe.team != p.team && foe.open() && way.length() <= far && around(towards(way) - p.turn).abs() < 0.8
            });
            Some((s, met.min_by(|a, b| at[*a].distance(at[i]).total_cmp(&at[*b].distance(at[i])))?))
        });
        let lands: Vec<_> = lands.collect();
        for (i, land) in lands.into_iter().enumerate() {
            let Some((s, j)) = land.filter(|l| self.players[l.1].open()) else { continue };
            self.players[i].struck = true;
            // Guarding is to hold away from the strike.
            let away = (at[j] - at[i]).dot(self.right) >= 0.;
            let (turn, back) = (towards(at[i] - at[j]), if away { RIGHT } else { LEFT });
            if self.players[i].act == Act::Reach {
                self.grab(i, j, turn);
                return;
            }
            let secret = self.players[i].secret;
            let foe = &mut self.players[j];
            let level = s.level();
            let n = LEVELS.iter().position(|l| *l == level).unwrap_or(0);
            let side = side(&s);
            let low = foe.held & DOWN != 0;
            let blocked = (foe.free() || foe.act == Act::Block)
                && foe.held & back != 0
                && (level == Level::Mid || low == (level == Level::Low));
            let heavy = secret || s.damage() >= 12;
            let height = s.height.clamp(0.4, 1.7);
            self.impact = Some(Impact { at: at[j].lerp(at[i], 0.25), height, age: 0, blocked, heavy });
            let kit = &self.kits[j];
            if blocked {
                foe.go(Act::Block, &kit.block[n][side], turn);
                foe.hurt[2] += s.damage() / 2;
                self.events.push(Event::Block);
                self.stop = 4;
                continue;
            }
            let counter = foe.act == Act::Strike;
            foe.combo += 1;
            let damage = damage(&s, counter, foe.combo, secret);
            foe.hurt[[0, 1, 3][n]] += damage;
            foe.power = (foe.power + damage as u32).min(3 * LEVEL);
            foe.hp = (foe.hp - damage).max(0);
            if foe.hp == 0 || foe.combo >= 3 || secret {
                foe.go(Act::Fall, &kit.fall[n][side], turn);
            } else if heavy {
                foe.go(Act::Hurt, &kit.stagger[n][side], turn);
            } else {
                foe.go(Act::Hurt, &kit.hurt[n][side], turn);
            }
            self.events.push(Event::Hit { side: j, heavy: heavy || foe.hp == 0 });
            if !secret {
                let p = &mut self.players[i];
                p.power = (p.power + 2 * damage as u32).min(3 * LEVEL);
            }
            self.stop = if heavy { 8 } else { 5 };
        }
        all.for_each(|i| self.wrest(i));
    }

    /// Both punches, soon enough, break a throw.
    fn wrest(&mut self, i: usize) {
        let p = &self.players[i];
        if p.act != Act::Throw(false) || p.tick >= 15 || p.press.is_none_or(|(_, pad, _)| pad & THROW != THROW) {
            return;
        }
        let (other, at) = (p.pair, [p.pos(), self.players[p.pair].pos()]);
        for (me, way) in [(i, at[1] - at[0]), (other, at[0] - at[1])] {
            let (p, kit) = (&mut self.players[me], &self.kits[me]);
            p.press = None;
            p.go(Act::Block, &kit.block[0][0], p.turn);
            p.turn = towards(way);
        }
        self.events.push(Event::Block);
    }

    fn grab(&mut self, i: usize, j: usize, turn: f32) {
        let kit = &self.kits[i];
        let k = self.players[i].throw % kit.throws.len().max(1);
        let Some([thrower, victim]) = kit.throws.get(k) else { return };
        let mut victim = victim.clone();
        if let Some(clip) = kit.victims.get(j).and_then(|v| v.get(k)) {
            victim.clip = *clip;
        }
        // The pair's motions share one space, the victim's.
        let base = self.players[j].pos() - turned(victim.root(0), turn);
        self.players[i].enter(Act::Throw(true), thrower, base, turn);
        self.players[j].enter(Act::Throw(false), &victim, base, turn);
        (self.players[i].pair, self.players[j].pair, self.players[j].press) = (j, i, None);
    }

    /// Bodies do not pass through each other, nor through walls.
    fn apart(&mut self) {
        let count = self.players.len();
        self.players.iter_mut().for_each(|p| p.touch = p.touch.saturating_add(1));
        for i in 0..count {
            for j in i + 1..count {
                let pair = [&self.players[i], &self.players[j]];
                // The two of a throw hold each other, and stay where they are for the others.
                let held = pair.map(|p| matches!(p.act, Act::Throw(_)));
                if held == [true; 2] {
                    continue;
                }
                let ready = |p: &Player| p.free() || p.act == Act::Block;
                let solid = pair.map(|p| match p.act {
                    Act::Strike => body::without(p.motion.strike.map(|s| s.limb)),
                    // Held up, the hands keep the other off. In a blow they may land.
                    _ if pair.into_iter().all(ready) => body::ALL,
                    _ => body::without(None),
                });
                let (Some(a), Some(b)) = (pair[0].body(), pair[1].body()) else { continue };
                let way = pair[1].pos() - pair[0].pos();
                let (gap, way) = (way.length(), way.normalize_or(self.right));
                let size = [&self.kits[i].size, &self.kits[j].size];
                let slide = body::overlap((&a, size[0], solid[0]), (&b, size[1], solid[1]), way, ROOM);
                if slide <= 0. {
                    continue;
                }
                for (me, other) in [(i, j), (j, i)] {
                    let p = &mut self.players[me];
                    if p.foe == other {
                        (p.touch, p.near) = (0, gap);
                    }
                }
                // Whoever stands makes way for the fallen, a step at a time.
                let push = way * (slide - ROOM).clamp(0., YIELD);
                let low = [i, j].map(|i| matches!(self.players[i].act, Act::Fall | Act::Down(_) | Act::Rise(_)));
                let firm = if held[0] || held[1] { held } else { low };
                let share =
                    [firm[1], firm[0]].map(|other| if firm[0] == firm[1] { 0.5 } else { f32::from(u8::from(other)) });
                self.players[i].push(-push * share[0]);
                self.players[j].push(push * share[1]);
            }
        }
        if self.phase == Phase::Intro {
            return;
        }
        let push = self.players.iter().map(|player| {
            let p = player.pos();
            let hip = self.keep(p) - p;
            let head = p + hip + player.head();
            hip + self.keep(head) - head
        });
        let push: Vec<Vec2> = push.collect();
        for (i, p) in self.players.iter_mut().enumerate() {
            // Both of a throw go the same way.
            p.push(push[i] + if matches!(p.act, Act::Throw(_)) { push[p.pair] } else { Vec2::ZERO });
        }
        if self.rules.practice {
            for p in self.players.iter_mut().filter(|p| p.free()) {
                p.hp = (p.hp + 1).min(HP);
                (p.trail, p.power, p.hurt) = (p.hp, 3 * LEVEL, [0; 4]);
            }
        }
    }
}
