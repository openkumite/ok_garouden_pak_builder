//! A fighter of this game in a match with those of others. The one they face is known here only by what a `View` says
//! of them, which the second player of the fight, a shadow, stands for.
use super::*;
use crate::{
    Fighter,
    body::{Joints, LIMBS, Pose},
    cpu::Cpu,
    heard,
    model::{Bones, Model, Part, SOLE},
    moves::Strike,
    pose::{self, Last},
};
use anyhow::{Context, Result};
use glam::{Mat4, Vec3Swizzles};
use ok_pak_common::{
    input::Pad,
    rig::{Joint, Rig},
    versus::{Attack, Contact, Grab, Impulse, Level as Height, Phase as Stage, Sweep, View},
};

/// Basis points of health for one of this game's.
const POINT: i32 = 10000 / HP;
/// The models are in centimetres.
const UNIT: f32 = 0.01;
/// Of a fist and a foot: with the other's body it is about as far as this game's own blows go past them.
const FIST: f32 = 0.2;
/// How far the hips are apart where a throw takes hold.
const GRASP: f32 = 1.3;

/// A sound of this game's and how loud it is, 1 being as it was recorded.
pub type Call = (String, f32);

struct Data {
    /// Who speaks.
    voice: u32,
    bones: Bones,
    /// The chest, the neck and the head.
    nodes: [usize; 3],
    joints: Joints,
    /// The joints of the skin, by their nodes.
    skin: Vec<(usize, Mat4)>,
    /// What of the body can touch the floor: the outermost points on each joint.
    ends: Vec<(usize, Vec3)>,
    rig: Rig,
}

#[derive(Clone)]
pub struct Guest {
    data: Arc<Data>,
    /// The guest, and the shadow of whom they face.
    fight: Fight,
    health: i32,
    /// Of the one in a throw.
    victim: i32,
    floor: f32,
    cpu: Option<Cpu>,
    /// Ticks until a blow lets go.
    stun: u32,
    /// Every node as it is shown, of the guest, and of the shadow while they throw it.
    shown: [Vec<Mat4>; 2],
    last: [Last; 2],
    /// Where the joints were a tick ago.
    previous: Option<Pose>,
    calls: Vec<Call>,
}

/// What to draw of a fighter.
pub struct Look {
    pub parts: Vec<Part>,
    pub pictures: Vec<image::RgbaImage>,
}

fn world(v: Vec2, y: f32) -> Vec3 {
    Vec3::new(v.x, y, v.y)
}
fn read(p: Pad) -> u16 {
    let ways = [(p.up, UP), (p.down, DOWN), (p.left, LEFT), (p.right, RIGHT)];
    ways.into_iter().fold(u16::from(p.buttons & 15), |all, (on, bit)| if on { all | bit } else { all })
}

/// The fighters of the disc look along +Z at rest, their left at +X.
fn kind(name: &str) -> Option<Joint> {
    use Joint::*;
    Some(match name {
        "BB_HIP" => Hips,
        "BB_KOSI" => Waist,
        "BB_MUNE" => Chest,
        "BB_ATAMA" => Head,
        "BB_SAKO_R" => CollarL,
        "BB_UDE1_R" => ArmL,
        "BB_UDE2_R" => ElbowL,
        "BB_HAND_R" => HandL,
        "BB_SAKO_L" => CollarR,
        "BB_UDE1_L" => ArmR,
        "BB_UDE2_L" => ElbowR,
        "BB_HAND_L" => HandR,
        "BB_ASHI1_R" => ThighL,
        "BB_ASHI2_R" => KneeL,
        "BB_ASHI3_R" => FootL,
        "BB_TUMA_R" => ToeL,
        "BB_ASHI1_L" => ThighR,
        "BB_ASHI2_L" => KneeR,
        "BB_ASHI3_L" => FootR,
        "BB_TUMA_L" => ToeR,
        _ => return None,
    })
}

impl Data {
    fn new(mut m: Model, parts: &[Part], kit: &Kit, voice: u32) -> Result<Self> {
        let skin = parts.first().and_then(|p| m.skins.get(p.skin)).context("no skin")?.clone();
        let names: Vec<_> = m.glb.nodes().map(|n| n.name().unwrap_or_default().to_owned()).collect();
        let mut above = vec![None; names.len()];
        for n in m.glb.nodes() {
            n.children().for_each(|c| above[c.index()] = Some(n.index()));
        }
        let slot = |node: usize| skin.iter().position(|s| s.0 == node);
        let bind = |(_, m): &(usize, Mat4)| {
            let mut at = m.inverse();
            at.w_axis = (at.w_axis.truncate() * UNIT).extend(1.);
            at
        };
        let rig = Rig::new(
            skin.iter().map(bind).collect(),
            skin.iter().map(|(n, _)| above[*n].and_then(slot)).collect(),
            skin.iter().map(|(n, _)| kind(&names[*n])).collect(),
            UNIT,
            None,
        );
        // Of each joint the points farthest out, as the skin has them at rest.
        let mut ends = vec![];
        for (joint, (node, bind)) in skin.iter().enumerate() {
            let on = parts.iter().flat_map(|p| p.points.iter().zip(&p.joints));
            let on = on.filter(|(_, j)| j.iter().max_by(|a, b| a.1.total_cmp(&b.1)).is_some_and(|j| j.0 == joint));
            let on: Vec<_> = on.map(|(v, _)| bind.transform_point3(v.pos.into())).collect();
            for way in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
                ends.extend(on.iter().max_by(|a, b| a.dot(way).total_cmp(&b.dot(way))).map(|p| (*node, *p)));
            }
        }
        let used: std::collections::BTreeSet<usize> = kit.motions().map(|m| m.clip).collect();
        m.bones.clips.retain(|i, _| used.contains(i));
        Ok(Self {
            voice,
            nodes: pose::watchers(&m)?,
            joints: Joints::new(&m)?,
            bones: std::mem::take(&mut m.bones),
            skin,
            ends,
            rig,
        })
    }
}

impl Guest {
    /// The guest and what to draw, from the fighter's file.
    pub fn load(file: &[u8], fighter: &Fighter, costume: usize) -> Result<(Self, Look)> {
        let costume = fighter.costumes.get(costume).context("No such costume")?;
        let mut m = Model::parse(file, &fighter.file, Some(costume))?;
        let (parts, pictures) = m.read(Some(costume))?;
        let kit = Arc::new(Kit::new(&mut m)?);
        let data = Data::new(m, &parts, &kit, fighter.number())?;
        let rules = Rules { mode: Mode::Duel, goal: 1, seconds: 0, practice: true };
        // The other game's arena holds them.
        let fight = Fight::new(rules, vec![kit; 2], vec![]);
        let mut guest = Self {
            data: Arc::new(data),
            fight,
            health: 10000,
            victim: 10000,
            floor: 0.,
            cpu: None,
            stun: 0,
            shown: Default::default(),
            last: Default::default(),
            previous: None,
            calls: vec![],
        };
        guest.reset(Vec3::ZERO, Vec3::X);
        Ok((guest, Look { parts, pictures }))
    }

    pub fn rig(&self) -> Rig {
        self.data.rig.clone()
    }
    pub fn inverse_bind(&self) -> impl Iterator<Item = &Mat4> {
        self.data.skin.iter().map(|s| &s.1)
    }
    fn me(&self) -> &Player {
        &self.fight.players[0]
    }
    pub fn position(&self) -> Vec3 {
        world(self.me().pos(), self.floor)
    }
    fn forward(&self) -> Vec3 {
        world(turned(Vec2::Y, self.me().turn), 0.)
    }
    pub fn motion(&self) -> String {
        format!("garouden_{}", self.me().motion.clip)
    }
    pub fn checksum(&self) -> u64 {
        u64::from(self.fight.hash()) << 32 | self.health as u64
    }
    pub fn set_cpu(&mut self, on: bool) {
        let at = self.me().base;
        // Two of them in one match do not think alike.
        self.cpu = on.then(|| self.cpu.take().unwrap_or_else(|| Cpu::new(7919 ^ (at.x * 1000.) as i32 as u32, 0)));
    }
    /// They stand and may do as they please.
    pub fn free(&self) -> bool {
        self.health > 0 && self.stun == 0 && self.me().free()
    }
    pub fn shift(&mut self, d: Vec3) {
        for p in &mut self.fight.players {
            p.push(d.xz());
        }
        self.last.iter_mut().for_each(|l| l.shift(d.with_y(0.)));
        self.shown.iter_mut().flatten().for_each(|m| m.w_axis += d.extend(0.));
        self.floor += d.y;
    }
    pub fn set_floor(&mut self, y: f32) {
        self.shift(Vec3::Y * (y - self.floor));
    }

    pub fn pose(&mut self, at: Vec3, forward: Vec3) {
        let turn = towards(forward.xz().normalize_or(Vec2::X));
        let ahead = turned(Vec2::Y, turn);
        let f = &mut self.fight;
        for ((p, kit), (pos, turn)) in
            f.players.iter_mut().zip(&f.kits).zip([(at.xz(), turn), (at.xz() + ahead * 2., turn + PI)])
        {
            let new = Player::new(pos, turn, &kit.stand, p.team);
            *p = Player { hp: p.hp, trail: p.hp, power: p.power, held: p.held, ..new };
        }
        f.phase = Phase::Fight;
        self.floor = at.y;
        (self.stun, self.last, self.previous) = (0, Default::default(), None);
        self.calls.clear();
        self.settle(world(at.xz() + ahead * 2., 1.6));
    }
    /// How long it takes, in ticks.
    pub fn win(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.pose(at, forward);
        let win = self.fight.kits[0].win.clone();
        self.fight.impact = None;
        // They stay as they end.
        self.fight.phase = Phase::Over(0);
        self.fight.players[0].go(Act::Pose, &win, towards(forward.xz()));
        self.settle(at);
        win.ticks + 60
    }
    /// The same before the first round; 0: they have no entrance.
    pub fn enter(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.pose(at, forward);
        let kit = Arc::clone(&self.fight.kits[0]);
        if kit.intro.ticks <= kit.stand.ticks {
            return 0;
        }
        self.fight.phase = Phase::Over(0);
        // They end where they will stand.
        let turn = towards(forward.xz());
        let base = at.xz() - turned(kit.intro.root(kit.intro.ticks), turn);
        self.fight.players[0].enter(Act::Pose, &kit.intro, base, turn);
        self.settle(at);
        kit.intro.ticks
    }
    pub fn reset(&mut self, at: Vec3, other: Vec3) {
        self.health = 10000;
        for p in &mut self.fight.players {
            (p.hp, p.power) = (HP, 0);
        }
        (self.fight.ticks, self.fight.impact) = (0, None);
        self.pose(at, other - at);
    }

    /// Takes the picture of this tick. `foe`: the other's head, over a floor at zero.
    fn settle(&mut self, foe: Vec3) {
        let d = &self.data;
        let held = matches!(self.me().act, Act::Throw(_));
        for i in 0..if held { 2 } else { 1 } {
            let mut now = self.last[i].next(&d.bones, d.nodes, &self.fight.players[i], foe);
            // Some motions go through the floor: stand them on it.
            let low = d.ends.iter().fold(0f32, |low, (n, p)| low.min(now[*n].transform_point3(*p).y));
            let up = self.floor + (-SOLE - low).max(0.);
            now.iter_mut().for_each(|m| m.w_axis.y += up);
            self.shown[i] = now;
        }
        if !held {
            self.last[1] = Last::default();
        }
    }
    fn joints(&self, i: usize) -> Vec<Mat4> {
        self.data.skin.iter().map(|(n, _)| self.shown[i].get(*n).copied().unwrap_or_default()).collect()
    }
    pub fn matrices(&self) -> Vec<Mat4> {
        self.joints(0)
    }
    pub fn partner_pose(&self) -> Vec<Mat4> {
        self.joints(1)
    }
    fn head(&self, i: usize) -> Option<Vec3> {
        Some(self.shown[i].get(self.data.nodes[2])?.w_axis.truncate())
    }

    /// Makes no sound, for whoever does not step now.
    pub fn hush(&mut self) {
        self.calls.clear();
    }
    pub fn calls(&self) -> &[Call] {
        &self.calls
    }
    /// The last blow, above their floor.
    pub fn impact(&self) -> Option<&Impact> {
        self.fight.impact.as_ref()
    }
    pub fn floor(&self) -> f32 {
        self.floor
    }
    /// The other is of another game, and has a voice there.
    fn hear(&mut self) {
        let n = self.fight.ticks;
        for event in std::mem::take(&mut self.fight.events) {
            let mut all = heard(event, n, |_| self.data.voice);
            match event {
                Event::Hit { side: 1, .. } | Event::Slam(1) => all.truncate(1),
                // The blow itself is heard from who gave it.
                Event::Hit { .. } | Event::Slam(_) => drop(all.remove(0)),
                _ => {}
            }
            self.calls.extend(all);
        }
    }

    /// The shadow does as the other does.
    fn mirror(&mut self, other: &View) {
        let kit = Arc::clone(&self.fight.kits[1]);
        let s = &mut self.fight.players[1];
        let near = other.windup.as_ref().map(|w| (&w.0, w.1)).or(other.attack.as_ref().map(|a| (a, 0)));
        // A strike of its own at that height stands for theirs.
        let strike = near.and_then(|(a, soon)| {
            let level = level(a.level);
            let meets = |m: &&Motion| m.strike.is_some_and(|s| s.level() == level);
            let m = kit.strikes.iter().flatten().find(meets)?;
            Some((m, m.strike?.tick.saturating_sub(soon)))
        });
        let (act, motion, tick) = match strike {
            _ if other.down => (Act::Down(true), &kit.down[0], 0),
            Some((m, tick)) => (Act::Strike, m, tick),
            _ if other.crouch => (Act::Guard(1), &kit.guard[1], 0),
            _ => (Act::Stand, &kit.stand, 0),
        };
        if s.motion.clip != motion.clip {
            s.motion = motion.clone();
        }
        (s.act, s.tick, s.struck, s.from) = (act, tick, false, None);
        s.hp = (other.health + POINT - 1) / POINT;
        s.turn = towards(other.forward.xz());
        s.base = Vec2::ZERO;
        s.base = other.position.xz() - s.pos();
    }

    pub fn step(&mut self, pad: Pad, other: &View, axis: Vec3, phase: Stage) {
        self.previous = Some(self.now());
        self.calls.clear();
        self.mirror(other);
        let fights = phase == Stage::Fight && self.health > 0;
        let f = &mut self.fight;
        f.right = axis.xz().normalize_or(Vec2::X);
        f.ticks += u32::from(fights);
        f.fade();
        let bits = match &mut self.cpu {
            _ if !fights || self.stun > 0 => 0,
            Some(cpu) => cpu.pad(f, 0),
            None => read(pad),
        };
        f.players[0].read(bits);
        // Bodies are kept apart by the match, not here.
        f.players[0].touch = u32::MAX;
        if self.stun > 0 {
            // The blow of another game holds as long as that game says.
            self.stun -= 1;
            let (p, kit) = (&mut f.players[0], &f.kits[0]);
            p.tick = p.tick.min(lasts(p.act, &p.motion).saturating_sub(2));
            if self.stun == 0 {
                p.go(Act::Stand, &kit.stand, p.turn);
            }
        }
        if fights && self.stun == 0 {
            f.control(0);
        }
        f.advance(0);
        self.hear();
        let head = other.head.unwrap_or(other.position + Vec3::Y * 1.6);
        self.settle(head - Vec3::Y * self.floor);
    }

    fn now(&self) -> Pose {
        self.data.joints.pose(&self.shown[0])
    }
    /// A ball at each joint, as thick as the limbs there.
    fn balls(&self) -> impl Iterator<Item = Sweep> {
        let now = self.now();
        let old = self.previous.unwrap_or(now);
        let size = self.fight.kits[0].size;
        (0..now.len()).map(move |i| {
            let limb = LIMBS.iter().rposition(|l| l.0 == i || l.1 == i).unwrap_or_default();
            Sweep { from: old[i], to: now[i], radius: size[limb].clamp(0.07, 0.22) }
        })
    }
    /// What others bump into: without the arms, and without the leg that strikes.
    pub fn body(&self) -> Vec<Sweep> {
        let p = self.me();
        let solid = body::without(p.motion.strike.filter(|_| p.act == Act::Strike).map(|s| s.limb));
        let on = |i: usize| LIMBS.iter().enumerate().any(|(k, l)| solid >> k & 1 != 0 && (l.0 == i || l.1 == i));
        // (the shoulders are ends of the trunk's limb that goes across)
        self.balls().enumerate().filter(|(i, _)| on(*i)).map(|(_, s)| Sweep { from: s.to, ..s }).collect()
    }

    /// The limb of a strike that is out now, from the middle of the body.
    fn limb(&self) -> Option<Sweep> {
        let p = self.me();
        let s = p.motion.strike.filter(|_| p.act == Act::Strike && !p.struck)?;
        // Its fist or foot, among the joints of the body.
        let to = self.now()[[6, 9, 12, 15][s.limb.min(3)]];
        let due = p.tick + 2 >= s.tick && p.tick <= s.tick + 4;
        due.then(|| Sweep { from: world(p.pos(), to.y), to, radius: FIST })
    }
    /// What this blow does, by this game's own reactions.
    fn attack(&self, s: Strike, volumes: Vec<Sweep>) -> Attack {
        let (p, kit) = (self.me(), &self.fight.kits[0]);
        let n = LEVELS.iter().position(|l| *l == s.level()).unwrap_or(0);
        let side = side(&s);
        let heavy = p.secret || s.damage() >= 12;
        // The third in a row knocks down.
        let falls = p.secret || p.chain >= 3;
        let hurt = |counter| damage(&s, counter, p.chain.max(1), p.secret);
        let hit = match () {
            _ if falls => &kit.fall[n][side],
            _ if heavy => &kit.stagger[n][side],
            _ => &kit.hurt[n][side],
        };
        let guard = &kit.block[n][side];
        let hips = |m: &Motion| m.body.iter().map(|b| b[0].y).fold(0., f32::max) / m.body[0][0].y;
        let points = |v: i32| v * POINT;
        let (way, guarded) = (goes(hit), goes(guard));
        Attack {
            name: self.motion(),
            level: match s.level() {
                Level::High => Height::High,
                Level::Mid => Height::Mid,
                Level::Low => Height::Low,
            },
            damage: points(hurt(false)),
            native_damage: hurt(false),
            impulses: Some([way, way, guarded]),
            turn: None,
            limb: s.limb as u32,
            kick: Some(s.limb > 1),
            stun: lasts(Act::Hurt, hit),
            knockdown: falls,
            counter_knockdown: falls,
            rise: falls.then(|| hips(hit) - 1.),
            counter_stun: lasts(Act::Hurt, hit),
            guard_stun: lasts(Act::Block, guard),
            counter_damage: points(hurt(true)),
            unblockable: false,
            volumes,
        }
    }

    pub fn view(&self) -> View {
        let p = self.me();
        let strike = p.motion.strike.filter(|_| p.act == Act::Strike && !p.struck);
        let soon = strike.filter(|s| p.tick + 2 < s.tick).map(|s| (s, s.tick - 2 - p.tick));
        // To hold away from the other.
        let back = if (self.fight.players[1].pos() - p.pos()).dot(self.fight.right) >= 0. { LEFT } else { RIGHT };
        let low = p.act == Act::Guard(1) || p.act == Act::Block && p.held & DOWN != 0;
        let [hips, ..] = self.now();
        View {
            position: self.position(),
            forward: self.forward(),
            health: self.health,
            crouch: low,
            guard: (p.free() || p.act == Act::Block) && p.held & back != 0,
            down: self.health == 0 || matches!(p.act, Act::Down(_)),
            air: p.act == Act::Fall && hips.y - self.floor > 0.6,
            attacking: strike.is_some(),
            invulnerable: matches!(p.act, Act::Rise(_) | Act::Throw(_) | Act::Pose),
            head: self.head(0),
            hurt: self.balls().collect(),
            attack: strike.zip(self.limb()).map(|(s, v)| self.attack(s, vec![v])),
            windup: soon.map(|(s, ticks)| (self.attack(s, vec![]), ticks)),
        }
    }

    pub fn connected(&mut self, h: &Contact) {
        let heavy = h.attack.native_damage >= 12 || h.attack.knockdown;
        let f = &mut self.fight;
        f.impact = Some(Impact { at: h.point.xz(), height: h.point.y - self.floor, age: 0, blocked: h.blocked, heavy });
        f.events.push(if h.blocked { Event::Block } else { Event::Hit { side: 1, heavy } });
        let p = &mut f.players[0];
        p.struck = true;
        if !p.secret && !h.blocked {
            p.power = (p.power + 2 * h.attack.native_damage as u32).min(3 * LEVEL);
        }
        self.hear();
    }

    pub fn hit(&mut self, h: &Contact, source: &View) {
        let f = &mut self.fight;
        let (p, kit) = (&mut f.players[0], &f.kits[0]);
        let way = source.position.xz() - p.pos();
        let turn = if way == Vec2::ZERO { p.turn } else { towards(way) };
        let taken = h.attack.damage / POINT;
        if !h.blocked {
            self.health = (self.health - h.attack.damage).max(0);
            p.power = (p.power + taken.max(0) as u32).min(3 * LEVEL);
        }
        p.hp = (self.health + POINT - 1) / POINT;
        if matches!(p.act, Act::Down(_)) && self.health > 0 {
            return;
        }
        let n = LEVELS.iter().position(|l| *l == level(h.attack.level)).unwrap_or(0);
        // It meets the side that was turned to them.
        let off = around(turn - p.turn);
        let side = if off.abs() < 0.8 { 0 } else { 1 + usize::from(off < 0.) };
        let (act, motion) = match () {
            _ if h.blocked => (Act::Block, &kit.block[n][side]),
            _ if h.attack.knockdown || self.health == 0 || p.act == Act::Fall => (Act::Fall, &kit.fall[n][side]),
            _ if h.attack.stun >= 45 => (Act::Hurt, &kit.stagger[n][side]),
            _ => (Act::Hurt, &kit.hurt[n][side]),
        };
        p.go(act, motion, turn);
        let stun = if h.blocked { h.attack.guard_stun } else { h.attack.stun };
        self.stun = if act == Act::Fall { 0 } else { stun.clamp(3, 75) };
        if !h.blocked {
            f.events.push(Event::Hit { side: 0, heavy: false });
        }
        self.hear();
    }

    /// Goes on by themselves, after another game had them.
    pub fn release(&mut self, v: &View) {
        self.health = v.health;
        self.pose(v.position, v.forward);
        let f = &mut self.fight;
        let (p, kit) = (&mut f.players[0], &f.kits[0]);
        p.hp = (v.health + POINT - 1) / POINT;
        if v.health <= 0 || v.down {
            // Lying already, not on the way there.
            p.go(Act::Down(true), &kit.down[0], p.turn);
            (p.from, self.last) = (None, Default::default());
            self.settle(v.position);
        }
    }

    pub fn grab(&self, other: &View) -> Option<Grab> {
        let p = self.me();
        let s = p.motion.strike.filter(|_| p.act == Act::Reach && !p.struck)?;
        let due = p.tick + 2 >= s.tick && p.tick <= s.tick + 4;
        let near = p.pos().distance(other.position.xz()) < GRASP;
        let at = other.hurt.first()?.to;
        (due && near && !self.fight.kits[0].throws.is_empty()).then(|| Grab {
            name: "garouden_throw".into(),
            low: false,
            volumes: vec![Sweep { from: at, to: at, radius: 0.3 }],
        })
    }
    pub fn begin_grab(&mut self, other: &View) {
        self.victim = other.health;
        let f = &mut self.fight;
        let turn = towards(f.players[0].pos() - f.players[1].pos());
        f.players[0].struck = true;
        f.grab(0, 1, turn);
        self.last[1] = Last::default();
        self.settle(self.position());
    }
    /// `escape`: the other presses what breaks a throw. True when it is over: the other lies, or got away.
    pub fn step_grab(&mut self, escape: bool) -> bool {
        self.calls.clear();
        let f = &mut self.fight;
        f.ticks += 1;
        f.fade();
        // A button held since before does not count.
        if f.players[1].tick == 0 {
            f.players[1].held = if escape { THROW } else { 0 };
        }
        f.players[0].read(0);
        f.players[1].read(if escape { THROW } else { 0 });
        // Count what this tick takes.
        f.players[1].hp = HP;
        (0..2).for_each(|i| f.advance(i));
        f.wrest(1);
        self.victim = (self.victim - (HP - f.players[1].hp) * POINT).max(0);
        self.hear();
        self.settle(self.position());
        self.fight.players[1].act != Act::Throw(false)
    }
    pub fn victim(&self) -> View {
        let p = &self.fight.players[1];
        View {
            health: self.victim,
            position: world(p.pos(), self.floor),
            forward: world(turned(Vec2::Y, p.turn), 0.),
            down: matches!(p.act, Act::Down(_)),
            head: self.head(1),
            ..View::default()
        }
    }
}

fn level(l: Height) -> Level {
    match l {
        Height::High => Level::High,
        Height::Low | Height::SpecialLow | Height::Ground => Level::Low,
        _ => Level::Mid,
    }
}
/// How far this reaction takes them back.
fn goes(m: &Motion) -> Impulse {
    let travel = m.root.last().zip(m.root.first()).map_or(0., |(a, b)| (b.y - a.y).max(0.));
    let speed = m.root.windows(2).map(|w| (w[0].y - w[1].y) / 2.).fold(0., f32::max);
    Impulse { speed, travel }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ok_pak_common::versus::{body_overlap, contacts};

    fn step(g: &mut [Guest; 2], pads: [Pad; 2]) {
        let seen = [g[0].view(), g[1].view()];
        for i in 0..2 {
            g[i].step(pads[i], &seen[1 - i], Vec3::X, Stage::Fight);
        }
        let seen = [g[0].view(), g[1].view()];
        for h in contacts([&seen[0], &seen[1]]) {
            g[h.attacker].connected(&h);
            g[1 - h.attacker].hit(&h, &seen[h.attacker]);
        }
        let by = Vec3::X * body_overlap(&g[0].body(), &g[1].body(), Vec3::X) / 2.;
        g[0].shift(-by);
        g[1].shift(by);
    }
    fn place(g: &mut [Guest; 2], apart: f32) {
        let at = [Vec3::X * -apart / 2., Vec3::X * apart / 2.];
        (0..2).for_each(|i| g[i].reset(at[i], at[1 - i]));
    }
    fn pad(buttons: u8) -> Pad {
        Pad { buttons, ..Pad::default() }
    }

    /// `GAROUDEN_ASSETS`: the assets of a built pak. Everybody stands, strikes, throws, falls and wins.
    #[test]
    fn everybody_fights_as_a_guest() {
        let Some(root) = std::env::var_os("GAROUDEN_ASSETS") else { return };
        let root = std::path::Path::new(&root);
        let index = crate::Index::parse(&std::fs::read(root.join("index.json")).unwrap()).unwrap();
        std::thread::scope(|scope| {
            for part in 0..6 {
                let index = &index;
                scope.spawn(move || {
                    for f in index.fighters.iter().skip(part).step_by(6) {
                        fights(&std::fs::read(root.join(&f.file)).unwrap(), f);
                    }
                });
            }
        });
    }
    fn fights(file: &[u8], f: &Fighter) {
        let who = f.name();
        let (me, look) = Guest::load(file, f, 0).unwrap();
        assert!(me.data.skin.len() <= 160 && !look.parts.is_empty(), "{who}: {} joints", me.data.skin.len());
        let rig = me.rig();
        let bone = |j| rig.bind[rig.slot(j).unwrap()].w_axis.truncate();
        assert!(bone(Joint::HandL).x < -0.3 && bone(Joint::HandR).x > 0.3, "{who}: hands");
        let mut g = [me.clone(), me];
        // They stand on the floor and look at each other.
        place(&mut g, 2.4);
        (0..40).for_each(|_| step(&mut g, [Pad::default(); 2]));
        let feet = [Joint::FootL, Joint::FootR].map(|j| g[0].matrices()[rig.slot(j).unwrap()].w_axis.y);
        assert!(feet.iter().all(|y| (0. ..0.45).contains(y)), "{who}: feet at {feet:?}");
        assert!(g[0].forward().x > 0.99 && g[1].forward().x < -0.99);
        // Every button hits from near, and three hits knock down.
        let mut landed = 0;
        for button in 0..4 {
            place(&mut g, 0.95);
            step(&mut g, [pad(1 << button), pad(0)]);
            (0..60).for_each(|_| step(&mut g, [pad(0); 2]));
            landed += usize::from(g[1].health < 10000);
        }
        // Held away from them it is guarded.
        place(&mut g, 0.95);
        let away = Pad { right: true, ..pad(0) };
        step(&mut g, [pad(1), away]);
        (0..60).for_each(|_| step(&mut g, [pad(0), away]));
        assert_eq!(g[1].health, 10000, "{who}: a guarded strike");
        // A throw ends with the other on the floor, or broken on both feet.
        let mut thrown = [0; 2];
        for escape in [false, true] {
            place(&mut g, 0.95);
            let mut seen = [g[0].view(), g[1].view()];
            for t in 0..60 {
                g[0].step(pad(if t < 2 { 3 } else { 0 }), &seen[1], Vec3::X, Stage::Fight);
                seen[0] = g[0].view();
                if g[0].grab(&seen[1]).is_some() {
                    break;
                }
            }
            assert!(g[0].grab(&seen[1]).is_some() || g[0].fight.kits[0].throws.is_empty(), "{who} grabs nobody");
            if g[0].fight.kits[0].throws.is_empty() {
                println!("{who} has no throws");
                break;
            }
            g[0].begin_grab(&seen[1]);
            let long = (0..400).find(|t| g[0].step_grab(escape && *t > 4));
            let v = g[0].victim();
            assert!(long.is_some() && v.down != escape, "{who}: {long:?}");
            thrown[usize::from(escape)] = v.health;
            assert!(g[0].partner_pose().iter().all(|m| m.is_finite()));
            g[1].release(&v);
        }
        assert!(thrown == [0; 2] || thrown == [10000 - SLAM * POINT, 10000], "{who}: {thrown:?}");
        println!("{who}: {landed} of 4 land");
        assert!(landed >= 3, "{who}: {landed} of 4 strikes land");
        let ticks = g[0].enter(Vec3::ZERO, Vec3::Z);
        let (first, mut moved, mut heard) = (g[0].matrices(), 0., 0);
        for _ in 0..ticks {
            step(&mut g, [pad(0); 2]);
            heard += g[0].calls().len();
            moved = first.iter().zip(g[0].matrices()).map(|(a, b)| a.w_axis.distance(b.w_axis)).fold(moved, f32::max);
        }
        println!("{who} enters in {ticks} ticks with {heard} sounds, moves by {moved:.1}");
        assert!(ticks == 0 || moved > 0.1, "{who} enters like a statue");
        g[0].win(Vec3::ZERO, Vec3::Z);
        (0..30).for_each(|_| step(&mut g, [pad(0); 2]));
        assert!(g[0].matrices().iter().all(|m| m.is_finite()));
    }
}
