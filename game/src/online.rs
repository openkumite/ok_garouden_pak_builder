//! Online rooms. Every computer sends its pad, waits for the others' and plays the same tick, so the menus and matches
//! that follow need no network code of their own.
use crate::{Course, Garouden, Page, cycle};
use kumite_sdk::{self as sdk, Input, Key, Room, button::*};

const SAVE: &str = "online";
pub const MODES: [(Course, &str); 3] =
    [(Course::Two, "1 VS 1"), (Course::Teams, "2 VS 2"), (Course::Free, "FREE FOR ALL")];
pub const ROWS: usize = 6;

pub struct Online {
    pub row: usize,
    /// Index into `MODES`. The host's choice counts.
    pub mode: usize,
    players: usize,
    pub host: bool,
    pub code: [u8; 5],
    pub digit: usize,
    pub server: String,
    pub editing: bool,
    pub note: String,
    /// In a room, and how many are there.
    pub open: bool,
    pub connected: u8,
    /// This computer's player once the game runs.
    pub seat: Option<usize>,
    /// Ticks spent waiting for somebody's pad.
    pub stalled: u32,
    last: [u16; 4],
}

impl Online {
    pub fn load() -> Self {
        let saved = sdk::saved(SAVE).and_then(|s| String::from_utf8(s).ok()).filter(|s| !s.is_empty());
        Self {
            row: 0,
            mode: 0,
            players: 4,
            host: true,
            code: [0; 5],
            digit: 0,
            server: saved.unwrap_or_else(|| sdk::preferences().server),
            editing: false,
            note: String::new(),
            open: false,
            connected: 0,
            seat: None,
            stalled: 0,
            last: [0; 4],
        }
    }
    pub fn players(&self) -> usize {
        if self.mode == 0 { 2 } else { self.players }
    }
    pub fn leave(&mut self) {
        if std::mem::take(&mut self.open) {
            sdk::room_leave();
        }
        (self.stalled, self.seat) = (0, None);
    }
    fn edit(&mut self, on: bool) {
        if self.editing != on {
            self.editing = on;
            sdk::typing(on);
            if !on {
                sdk::save(SAVE, self.server.as_bytes());
            }
        }
    }
    pub fn text(&mut self, text: &str) {
        for c in text.chars().filter(|_| self.editing) {
            if c == '\u{8}' {
                self.server.pop();
            } else if c.is_ascii_graphic() && self.server.len() < 192 {
                self.server.push(c);
            }
        }
    }
    /// True to leave the page.
    pub fn key(&mut self, key: Key) -> bool {
        let confirm = matches!(key, Key::Start | Key::Button(0 | 2));
        if self.open {
            // Only Back does anything while the room fills. `sync` sees to it.
            return false;
        }
        if self.editing {
            if matches!(key, Key::Start | Key::Back) {
                self.edit(false);
            }
            return false;
        }
        let by = match key {
            Key::Left => -1,
            Key::Right => 1,
            _ => 0,
        };
        match key {
            Key::Back => return true,
            Key::Up => self.row = cycle(self.row, -1, ROWS),
            Key::Down => self.row = cycle(self.row, 1, ROWS),
            _ => {}
        }
        match self.row {
            0 => self.mode = cycle(self.mode, by, MODES.len()),
            1 if self.mode > 0 => self.players = 2 + cycle(self.players - 2, by, 3),
            2 if by != 0 => self.host = !self.host,
            3 => {
                self.digit = cycle(self.digit, by, self.code.len());
                let turn = match key {
                    Key::Button(0) => 1,
                    Key::Button(1) => -1,
                    _ => 0,
                };
                let digit = &mut self.code[self.digit];
                *digit = cycle(usize::from(*digit), turn, 10) as u8;
            }
            4 if confirm => self.edit(true),
            5 if confirm => {
                let code: String = self.code.iter().map(|n| char::from(b'0' + n)).collect();
                self.note.clear();
                (self.connected, self.stalled, self.last) = (0, 0, [0; 4]);
                // The host's rules hold: `setup` is what everyone gets.
                let setup = format!("{} {}", self.mode, self.players());
                self.open = sdk::room_open(self.host, &code, Some(&self.server), self.players() as u8, &setup);
                if !self.open {
                    self.note = "ONLINE PLAY IS NOT POSSIBLE HERE".into();
                }
            }
            _ => {}
        }
        false
    }
}

impl Garouden {
    fn part_ways(&mut self, why: &str) {
        self.go(Page::Online);
        self.online.note = why.into();
    }
    /// What every player did this tick, the same on all computers. None while it is still on its way.
    pub fn sync(&mut self, input: &Input) -> Option<Input> {
        // In a match the pause has the way out, for all.
        if self.page != Page::Battle && input.keys.iter().any(|k| k.1 == Key::Back) {
            self.part_ways("");
            return None;
        }
        let setup = match sdk::room() {
            Room::Failed(why) => {
                self.part_ways(&why);
                return None;
            }
            Room::Waiting { connected } => {
                self.online.connected = connected;
                return None;
            }
            Room::Playing { seat, setup } => {
                self.online.seat = Some(usize::from(seat));
                setup
            }
        };
        if self.page == Page::Online {
            let numbers = setup.split_once(' ').and_then(|(m, n)| Some((m.parse().ok()?, n.parse().ok()?)));
            let Some((&(course, _), players @ 2..=4)) = numbers.and_then(|(m, n): (usize, _)| Some((MODES.get(m)?, n)))
            else {
                self.part_ways("THE HOST HAS ANOTHER VERSION");
                return None;
            };
            // The same start on all computers.
            (self.seed, self.arena, self.score) = (1, 1, [0; 2]);
            self.begin(course, players);
        }
        let state = self.picks.iter().fold(self.fight.as_ref().map_or(self.clock, |f| f.hash()), |h, p| {
            h.wrapping_mul(31) ^ (p.id * 8 + p.costume) as u32
        });
        // Escape goes along as start: the pause has the way out.
        let back = input.keys.iter().any(|k| k.1 == Key::Back);
        let pad = input.pads[0] & (UP | DOWN | LEFT | RIGHT | START | 15) | if back { START } else { 0 };
        let Some(pads) = sdk::room_advance(pad, state) else {
            self.online.stalled += 1;
            return None;
        };
        self.online.stalled = 0;
        let menu = [
            (UP, Key::Up),
            (DOWN, Key::Down),
            (LEFT, Key::Left),
            (RIGHT, Key::Right),
            (START, Key::Start),
            (1, Key::Button(0)),
            (2, Key::Button(1)),
            (4, Key::Button(2)),
            (8, Key::Button(3)),
        ];
        let mut keys = vec![];
        for (i, (now, last)) in pads.into_iter().zip(self.online.last).enumerate() {
            // Everyone chooses their own fighter, and the first player the arena.
            let turn = self.page != Page::Arena || i == 0;
            keys.extend(menu.iter().filter(|(b, _)| turn && now & !last & b != 0).map(|&(_, k)| (i as u8, k)));
        }
        self.online.last = pads;
        Some(Input { pads, keys, ..Default::default() })
    }
}
