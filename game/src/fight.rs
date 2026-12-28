//! The fight, 60 ticks a second: made of the disc's motions, with rules of this pak's own.
use crate::moves::{Kit, LEVELS, Level, Motion};
use glam::Vec2;
use kumite_sdk::button::{DOWN, LEFT, RIGHT, UP};
use std::f32::consts::{PI, TAU};

pub const HP: i32 = 100;
pub const GOAL: u8 = 2;
const SECONDS: u32 = 60;
const BODY: f32 = 0.7;
const THROW: u16 = 3; // both punches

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
    Rise,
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

impl Player {
    fn new(at: Vec2, turn: f32, stand: &Motion) -> Self {
        let base = at - turned(stand.root(0), turn);
        Self {
            act: Act::Stand,
            motion: stand.clone(),
            tick: 0,
            serial: 0,
            base,
            turn,
            hp: HP,
            trail: HP,
            combo: 0,
            struck: false,
            chain: 0,
            held: 0,
            press: None,
            throw: 0,
        }
    }
    pub fn pos(&self) -> Vec2 {
        self.base + turned(self.motion.root(self.tick), self.turn)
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
        (self.act, self.motion, self.base, self.turn) = (act, motion.clone(), base, turn);
        self.tick = 0;
        self.struck = false;
        self.serial += 1;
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
    fn open(&self) -> bool {
        !matches!(self.act, Act::Fall | Act::Down(_) | Act::Rise | Act::Throw(_) | Act::Pose)
    }
}

pub struct Fight {
    pub players: [Player; 2],
    pub kits: [Kit; 2],
    /// The outline a fighter stays inside of, then what stands in it.
    walls: Vec<Vec<[f32; 2]>>,
    /// Where a round starts.
    centre: Vec2,
    pub wins: [u8; 2],
    pub round: u8,
    pub time: u32,
    pub phase: Phase,
    pub impact: Option<Impact>,
    pub events: Vec<Event>,
    pub practice: bool,
    pub ticks: u32,
    stop: u32,
}

impl Fight {
    pub fn new(kits: [Kit; 2], walls: Vec<Vec<[f32; 2]>>, practice: bool) -> Self {
        let players = [0, 1].map(|i| Player::new(Vec2::ZERO, 0., &kits[i].stand));
        let mut f = Self {
            players,
            kits,
            walls,
            centre: Vec2::ZERO,
            wins: [0; 2],
            round: 0,
            time: 0,
            phase: Phase::Intro,
            impact: None,
            events: vec![],
            practice,
            ticks: 0,
            stop: 0,
        };
        // The middle, or a place beside it with nothing in it.
        let places = [[0., 0.], [0., 2.8], [0., -2.8], [2.8, 0.], [-2.8, 0.]].map(Vec2::from);
        let clear = |c: &Vec2| [-1.1, 0., 1.1].iter().all(|x| f.keep(*c + Vec2::X * *x) == *c + Vec2::X * *x);
        f.centre = places.into_iter().find(clear).unwrap_or_default();
        f.start();
        for (p, kit) in f.players.iter_mut().zip(&f.kits).filter(|_| !practice) {
            // The walk-on ends where the fight starts.
            let base = p.pos() - turned(kit.intro.root(kit.intro.ticks), p.turn);
            p.enter(Act::Pose, &kit.intro, base, p.turn);
        }
        f.phase = if practice { Phase::Fight } else { Phase::Intro };
        f
    }
    fn start(&mut self) {
        self.round += 1;
        self.time = SECONDS * 60;
        for i in 0..2 {
            let side = if i == 0 { -1. } else { 1. };
            let at = self.keep(self.centre + Vec2::new(side * 1.1, 0.));
            self.players[i] = Player::new(at, towards(Vec2::new(-side, 0.)), &self.kits[i].stand);
        }
        self.phase = Phase::Ready(0);
    }
    pub fn winner(&self) -> Option<usize> {
        let [a, b] = [0, 1].map(|i| self.players[i].hp);
        (a != b).then_some(usize::from(b > a))
    }
    pub fn finished(&self) -> bool {
        self.wins.iter().any(|w| *w >= GOAL)
    }
    pub fn gap(&self) -> f32 {
        self.players[0].pos().distance(self.players[1].pos())
    }

    /// Nearest place where a fighter can stand.
    fn keep(&self, mut p: Vec2) -> Vec2 {
        const ROOM: f32 = 0.35;
        for (i, shape) in self.walls.iter().enumerate().rev() {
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

    pub fn tick(&mut self, pads: [u16; 2]) {
        self.ticks += 1;
        if let Some(hit) = &mut self.impact {
            hit.age += 1;
        }
        self.impact = self.impact.filter(|i| i.age < 16);
        for (p, pad) in self.players.iter_mut().zip(pads) {
            let new = pad & !p.held & 15;
            p.press = if new != 0 {
                Some((new, pad, 0))
            } else {
                p.press.map(|(b, h, n)| (b, h, n + 1)).filter(|x| x.2 < 12)
            };
            p.held = pad;
            p.trail = (p.trail - 1).max(p.hp);
        }
        if self.stop > 0 {
            self.stop -= 1;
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
                if !self.practice {
                    self.time -= 1;
                }
                for i in 0..2 {
                    self.control(i);
                }
            }
            Phase::Over(n) => {
                self.phase = Phase::Over(n + 1);
                if n == 70
                    && let Some(w) = self.winner()
                    && self.players[w].free()
                {
                    let turn = self.players[w].turn;
                    self.players[w].go(Act::Pose, &self.kits[w].win, turn);
                }
                if n >= 260 && !self.finished() {
                    self.start();
                }
            }
        }
        self.advance();
        if self.phase == Phase::Fight {
            self.contacts();
            let out = self.players.iter().any(|p| p.hp <= 0);
            if out || self.time == 0 && !self.practice {
                self.phase = Phase::Over(0);
                self.events.push(Event::Over);
                match self.winner() {
                    Some(w) => self.wins[w] += 1,
                    None => self.wins = self.wins.map(|w| w + 1),
                }
                if self.wins == [GOAL; 2] {
                    self.wins = [GOAL - 1; 2]; // both down in the last round: one more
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
        let (gap, foe) = (self.gap(), &self.players[1 - i]);
        let turn = towards(foe.pos() - self.players[i].pos());
        let threat = foe.threat().is_some() && gap < 2.8;
        let (p, kit) = (&mut self.players[i], &self.kits[i]);
        let (ahead, back) = if i == 0 { (RIGHT, LEFT) } else { (LEFT, RIGHT) };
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
        // The camera sees the first fighter's right side.
        let side = if i == 0 { [2, 3] } else { [3, 2] };
        let (act, motion) = match pad {
            _ if pad & back != 0 && pad & DOWN != 0 => (Act::Guard(1), &kit.guard[1]),
            _ if pad & back != 0 && threat => (Act::Guard(0), &kit.guard[0]),
            _ if pad & back != 0 => (Act::Walk(1), &kit.walk[1]),
            _ if pad & ahead != 0 && gap > BODY + 0.15 => (Act::Walk(0), &kit.walk[0]),
            _ if pad & UP != 0 => (Act::Walk(side[0]), &kit.walk[side[0]]),
            _ if pad & DOWN != 0 => (Act::Walk(side[1]), &kit.walk[side[1]]),
            _ => (Act::Stand, &kit.stand),
        };
        if act != p.act {
            p.go(act, motion, p.turn);
        }
    }

    /// Moves everyone's motion on a tick, and to the next where it ends.
    fn advance(&mut self) {
        for i in 0..2 {
            let turn = towards(self.players[1 - i].pos() - self.players[i].pos());
            let (p, kit) = (&mut self.players[i], &self.kits[i]);
            p.tick += 1;
            if p.act == Act::Throw(false) && p.tick == p.motion.ticks * 3 / 5 {
                p.hp = (p.hp - 20).max(if self.phase == Phase::Fight { 0 } else { 1 });
                self.events.push(Event::Slam(i));
            }
            let end = match p.act {
                Act::Block => 30,
                Act::Hurt if p.motion.ticks < 60 => 40,
                _ => u32::MAX,
            };
            let rise = p.hp > 0 && matches!(p.act, Act::Down(_)) && (p.press.is_some() && p.tick > 14 || p.tick > 45);
            if p.tick < p.motion.ticks.min(end) && !rise {
                continue;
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
                    p.go(Act::Rise, &kit.rise[usize::from(!back)], p.turn);
                    p.press = None;
                }
                (Act::Down(_), _) => p.tick = p.tick.min(p.motion.ticks),
                (Act::Pose, _) if matches!(self.phase, Phase::Over(_)) => p.tick = p.motion.ticks,
                _ => {
                    // The side a clip ends on may be the other one: a thrower faces their victim again.
                    let turn = if matches!(p.act, Act::Rise | Act::Throw(_)) { turn } else { p.turn };
                    p.go(Act::Stand, &kit.stand, turn);
                    (p.combo, p.chain) = (0, 0);
                }
            }
        }
    }

    fn contacts(&mut self) {
        let gap = self.gap();
        let at = [0, 1].map(|i| self.players[i].pos());
        let lands = [0, 1].map(|i| {
            let (p, foe) = (&self.players[i], &self.players[1 - i]);
            let ahead = around(towards(at[1 - i] - at[i]) - p.turn).abs() < 0.8;
            let s = p.motion.strike?;
            let far = if p.act == Act::Reach { 1.3 } else { s.reach + 0.32 };
            let due = p.tick + 2 >= s.tick && p.tick <= s.tick + 4;
            (matches!(p.act, Act::Strike | Act::Reach) && !p.struck && due && ahead && gap <= far && foe.open())
                .then_some(s)
        });
        for i in 0..2 {
            let Some(s) = lands[i] else { continue };
            self.players[i].struck = true;
            let to_foe = towards(at[1 - i] - at[i]);
            let (turn, back) = (to_foe + PI, if i == 1 { LEFT } else { RIGHT });
            if self.players[i].act == Act::Reach {
                self.grab(i, at[1 - i], turn);
                return;
            }
            let foe = &mut self.players[1 - i];
            let level = s.level();
            let n = LEVELS.iter().position(|l| *l == level).unwrap_or(0);
            // A left hook lands on the right side of who faces it.
            let side = if s.hook { 2 - s.limb % 2 } else { 0 };
            let low = foe.held & DOWN != 0;
            let blocked = (foe.free() || foe.act == Act::Block)
                && foe.held & back != 0
                && (level == Level::Mid || low == (level == Level::Low));
            let heavy = s.damage() >= 12;
            let height = s.height.clamp(0.4, 1.7);
            self.impact = Some(Impact { at: at[1 - i].lerp(at[i], 0.25), height, age: 0, blocked, heavy });
            let kit = &self.kits[1 - i];
            if blocked {
                foe.go(Act::Block, &kit.block[n][side], turn);
                self.events.push(Event::Block);
                self.stop = 4;
                continue;
            }
            let counter = foe.act == Act::Strike;
            foe.combo += 1;
            let damage = s.damage() * if counter { 13 } else { 10 } * (12 - 2 * foe.combo.min(4) as i32) / 100;
            foe.hp = (foe.hp - damage).max(0);
            if foe.hp == 0 || foe.combo >= 3 {
                foe.go(Act::Fall, &kit.fall[n][side], turn);
            } else if heavy {
                foe.go(Act::Hurt, &kit.stagger[n][side], turn);
            } else {
                foe.go(Act::Hurt, &kit.hurt[n][side], turn);
            }
            self.events.push(Event::Hit { side: 1 - i, heavy: heavy || foe.hp == 0 });
            self.stop = if heavy { 8 } else { 5 };
        }
        // Both punches, soon enough, break a throw.
        for i in 0..2 {
            let p = &self.players[i];
            if p.act == Act::Throw(false) && p.tick < 15 && p.press.is_some_and(|(_, pad, _)| pad & THROW == THROW) {
                for (p, kit) in self.players.iter_mut().zip(&self.kits) {
                    p.press = None;
                    let turn = p.turn;
                    p.go(Act::Block, &kit.block[0][0], turn);
                }
                let (a, b) = (at[0], at[1]);
                self.players[0].turn = towards(b - a);
                self.players[1].turn = towards(a - b);
                self.events.push(Event::Block);
            }
        }
    }

    fn grab(&mut self, i: usize, at: Vec2, turn: f32) {
        let kit = &self.kits[i];
        let Some(pair) = kit.throws.get(self.players[i].throw % kit.throws.len().max(1)) else { return };
        // The pair's motions share one space, the victim's.
        let base = at - turned(pair[1].root(0), turn);
        self.players[i].enter(Act::Throw(true), &pair[0], base, turn);
        self.players[1 - i].enter(Act::Throw(false), &pair[1], base, turn);
        self.players[1 - i].press = None;
    }

    /// Bodies do not pass through each other, nor through walls.
    fn apart(&mut self) {
        let at = [0, 1].map(|i| self.players[i].pos());
        let thrown = self.players.iter().any(|p| matches!(p.act, Act::Throw(_)));
        let lying = self.players.iter().any(|p| matches!(p.act, Act::Down(_) | Act::Fall));
        let gap = at[0].distance(at[1]);
        if gap < BODY && !thrown && !lying {
            let push = (at[1] - at[0]).normalize_or(Vec2::X) * (BODY - gap) / 2.;
            self.players[0].base -= push;
            self.players[1].base += push;
        }
        if self.phase == Phase::Intro {
            return;
        }
        let mut push = [0, 1].map(|i| {
            let p = self.players[i].pos();
            self.keep(p) - p
        });
        if thrown {
            push = [push[0] + push[1]; 2];
        }
        for (p, push) in self.players.iter_mut().zip(push) {
            p.base += push;
        }
        if self.practice {
            for p in &mut self.players {
                if p.free() && p.hp < HP {
                    p.hp += 1;
                    p.trail = p.hp;
                }
            }
        }
    }
}
