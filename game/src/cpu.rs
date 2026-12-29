//! The computer's pad: it decides a few times a second and presses what a player would.
use crate::{
    fight::{Act, Fight, LEVEL},
    moves::Level,
};
use kumite_sdk::button::{DOWN, LEFT, RIGHT, UP};

#[derive(Clone)]
pub struct Cpu {
    seed: u32,
    hold: u16,
    wait: u32,
    /// How well it plays: 0, 1 or 2.
    level: u32,
}

impl Cpu {
    pub fn new(seed: u32, level: u32) -> Self {
        Self { seed, hold: 0, wait: 0, level }
    }
    fn roll(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 16) % 100
    }
    pub fn pad(&mut self, f: &Fight, i: usize) -> u16 {
        if self.wait > 0 {
            self.wait -= 1;
            return self.hold;
        }
        let (me, foe, gap) = (&f.players[i], &f.players[f.foe(i)], f.gap(i));
        let (ahead, back) = if me.right { (RIGHT, LEFT) } else { (LEFT, RIGHT) };
        let roll = self.roll();
        if let Some((level, soon)) = foe.threat().filter(|_| gap < 2.4) {
            // It sees a strike coming about half the time, as good as it is.
            self.wait = soon + 5;
            self.hold = if roll < 20 + 25 * self.level { back | if level == Level::Low { DOWN } else { 0 } } else { 0 };
            return self.hold;
        }
        self.wait = 20 - 6 * self.level.min(2) + roll % 13;
        self.hold = 0;
        if matches!(foe.act, Act::Fall | Act::Down(_) | Act::Rise(_)) {
            self.hold = if gap < 1.6 { back } else { 0 };
            return self.hold;
        }
        if me.act == Act::Strike {
            self.wait = 2;
            return if roll < 30 { 1 << (self.roll() % 4) } else { 0 };
        }
        let (button, way) = (self.roll() as usize % 4, self.roll() as usize % 3);
        let strike = &f.kits[i].strikes[button][way];
        let range = strike.strike.map_or(0., |s| s.reach + strike.root(s.tick).y - strike.root(0).y);
        if gap < 1.2 && me.power >= LEVEL && roll < 25 {
            return 12;
        }
        if gap < 1.5 && roll < 12 {
            return 3 | if way == 1 { ahead } else { 0 };
        }
        if gap < range + 0.25 && roll < 70 {
            return 1 << button | [0, ahead, DOWN][way];
        }
        self.hold = match roll {
            0..=69 if gap > 1.3 => ahead,
            70..=79 => UP,
            80..=89 => DOWN,
            90..=95 => back,
            _ => 0,
        };
        self.hold
    }
}
