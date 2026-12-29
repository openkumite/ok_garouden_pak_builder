//! The rules with made-up motions, then every fighter and arena of a built pak (OK_GAROUDEN_PAK).
use super::*;
use fight::{Act, LEVEL, Phase};
use glam::{Vec2, Vec3};
use kumite_sdk::{Call, button::*};
use moves::{Level, Lying, Motion, Strike};

/// A motion of so many ticks that goes so far ahead.
fn motion(clip: usize, ticks: u32, ahead: f32) -> Motion {
    let n = ticks.div_ceil(2);
    let root: Vec<Vec2> = (0..=n).map(|k| Vec2::new(0., ahead * k as f32 / n as f32)).collect();
    let body = root.iter().map(|r| upright().map(|p| p + Vec3::Z * r.y)).collect();
    Motion { clip, ticks, root, body, ..Default::default() }
}
/// A trunk with a head, everything else inside it.
fn upright() -> body::Pose {
    let mut pose = [Vec3::Y; 16];
    for (p, y) in pose.iter_mut().zip([1., 1.2, 1.4, 1.6]) {
        p.y = y;
    }
    pose
}
fn kit() -> Kit {
    let strike = |clip, limb, height| Motion {
        strike: Some(Strike { tick: 16, reach: 0.8, height, limb, hook: false }),
        ..motion(clip, 46, 0.4)
    };
    let lying = Some(Lying { back: true, turn: 0. });
    let side = |clip: usize, ticks, ahead| [0, 1, 2].map(|k| motion(clip + k, ticks, ahead));
    let fall = [0, 1, 2].map(|k| Motion { lying, ..motion(60 + k, 50, -1.2) });
    let mut thrower = motion(80, 120, 0.);
    thrower.root.iter_mut().for_each(|r| r.y = 0.93);
    // On the back, the head away from where they looked.
    let mut flat = motion(70, 60, 0.);
    flat.body.iter_mut().flatten().for_each(|p| *p = Vec3::new(0., 0.15, 1. - p.y));
    Kit {
        size: [0.17; 12],
        stand: motion(0, 60, 0.),
        walk: [motion(1, 48, 2.), motion(2, 52, -1.6), motion(3, 40, 0.), motion(4, 40, 0.)],
        strikes: [0, 1, 2, 3].map(|b| [(1.4, 0), (1., 1), (0.6, 2)].map(|(h, w)| strike(10 + b * 3 + w, b, h))),
        reach: strike(30, 0, 1.3),
        throws: vec![[thrower, Motion { lying, ..motion(81, 120, 0.) }]],
        victims: vec![],
        guard: [motion(5, 50, 0.), motion(6, 50, 0.)],
        block: [0, 1, 2].map(|k| side(40 + k * 3, 50, 0.)),
        hurt: [0, 1, 2].map(|k| side(50 + k * 3, 50, -0.6)),
        stagger: [0, 1, 2].map(|k| side(50 + k * 3, 100, -0.6)),
        fall: [fall.clone(), fall.clone(), fall],
        down: [flat.clone(), flat],
        rise: [motion(72, 60, 0.), motion(73, 60, 0.)],
        intro: motion(74, 60, 1.),
        win: motion(75, 60, 0.),
    }
}
/// Of so many fighters in a room of these walls.
fn fight(mode: Mode, count: usize, walls: Vec<Vec<[f32; 2]>>, practice: bool) -> Fight {
    let rules = Rules { mode, goal: 2, seconds: 60, practice };
    Fight::new(rules, (0..count).map(|_| kit().into()).collect(), walls)
}
fn duel(walls: Vec<Vec<[f32; 2]>>, practice: bool) -> Fight {
    fight(Mode::Duel, 2, walls, practice)
}
/// A fight with both at arm's length.
fn close() -> Fight {
    let mut f = duel(vec![square(6., 6.)], true);
    f.players[0].base.x = -0.45;
    f.players[1].base.x = 0.45;
    f
}
fn run(f: &mut Fight, ticks: u32, [a, b]: [u16; 2]) {
    (0..ticks).for_each(|_| f.tick([a, b, 0, 0]));
}

#[test]
fn a_strike_lands_and_guards_hold_at_their_height() {
    // Button with direction, the other's pad, whether it is guarded.
    for (strike, pad, guarded) in [
        (1, 0, false),
        (1, RIGHT, true),
        (1, RIGHT | DOWN, false),
        (DOWN | 4, RIGHT, false),
        (DOWN | 4, RIGHT | DOWN, true),
        (RIGHT | 2, RIGHT, true),
        (RIGHT | 2, RIGHT | DOWN, true),
    ] {
        let mut f = close();
        f.tick([strike, pad, 0, 0]);
        run(&mut f, 24, [0, pad]);
        let foe = &f.players[1];
        assert_eq!(
            (foe.act, foe.hp == fight::HP),
            if guarded { (Act::Block, true) } else { (Act::Hurt, false) },
            "{strike} {pad}"
        );
        assert_eq!(f.impact.map(|i| i.blocked), Some(guarded));
    }
    let mut far = duel(vec![square(6., 6.)], true);
    far.players[1].base.x = 3.;
    far.tick([1, 0, 0, 0]);
    run(&mut far, 60, [0; 2]);
    assert_eq!((far.players[1].hp, far.players[0].act), (fight::HP, Act::Stand));
}

#[test]
fn three_hits_knock_down_and_the_fallen_get_up() {
    let mut f = close();
    for button in [1, 2, 4] {
        f.tick([button, 0, 0, 0]);
        run(&mut f, 26, [0; 2]);
    }
    assert!(matches!(f.players[1].act, Act::Fall | Act::Down(true)), "{:?}", f.players[1].act);
    let hp = f.players[1].hp;
    f.tick([8, 0, 0, 0]);
    run(&mut f, 30, [0; 2]);
    assert_eq!(f.players[1].hp, hp, "no strikes on the fallen");
    run(&mut f, 200, [0; 2]);
    assert!(f.players.iter().all(|p| p.act == Act::Stand && p.combo == 0));
    // They look at each other again.
    let ahead = fight::turned(Vec2::Y, f.players[1].turn);
    assert!(ahead.dot((f.players[0].pos() - f.players[1].pos()).normalize()) > 0.99);
}

#[test]
fn both_punches_throw_and_break_throws() {
    let mut f = close();
    f.tick([3, 0, 0, 0]);
    run(&mut f, 20, [0, RIGHT]); // a guard does not help
    assert_eq!([f.players[0].act, f.players[1].act], [Act::Throw(true), Act::Throw(false)]);
    assert!((f.gap(0) - 0.93).abs() < 0.01, "the pair keeps its distance: {}", f.gap(0));
    let mut broken = close();
    broken.tick([3, 0, 0, 0]);
    run(&mut broken, 18, [0; 2]);
    broken.tick([0, 3, 0, 0]);
    assert_eq!(broken.players[1].act, Act::Block);
    run(&mut f, 80, [0; 2]);
    assert_eq!(f.players[1].hp, fight::HP - 20);
    run(&mut broken, 150, [0; 2]);
    assert_eq!(broken.players[1].hp, fight::HP);
}

#[test]
fn walls_hold_and_rounds_end() {
    let room = vec![
        vec![[-3., -3.], [-3., 3.], [3., 3.], [3., -3.]],
        vec![[-2., -0.5], [-2., 0.5], [-1.5, 0.5], [-1.5, -0.5]],
    ];
    let mut f = duel(room, false);
    assert_eq!(f.phase, Phase::Intro);
    f.tick([1, 0, 0, 0]);
    run(&mut f, 110, [0; 2]);
    assert_eq!(f.phase, Phase::Fight);
    run(&mut f, 200, [LEFT, RIGHT]);
    let [a, b] = [0, 1].map(|i| f.players[i].pos());
    assert!(a.x > -1.5 && b.x > 2.6 && b.x < 2.7, "stopped by the post and the wall: {a} {b}");
    f.players[1].hp = 40;
    run(&mut f, 62 * 60, [0; 2]);
    assert_eq!(f.wins, [1, 0], "more health at time up");
    assert_eq!((f.round, f.players[1].hp), (2, fight::HP));
}

#[test]
fn the_fallen_have_room() {
    let mut f = duel(vec![square(2., 6.)], true);
    f.players[0].base.x = 0.5;
    f.players[1].base.x = 1.4;
    for button in [1, 2, 4] {
        f.tick([button, 0, 0, 0]);
        run(&mut f, 26, [0; 2]);
    }
    run(&mut f, 60, [RIGHT, 0]);
    let foe = &f.players[1];
    assert!(matches!(foe.act, Act::Down(true)), "{:?}", foe.act);
    assert!(foe.pos().x < 2. - 1., "the head is not in the wall: {}", foe.pos());
    // The first still walks ahead, up to the fallen body.
    assert!((0.3..0.4).contains(&f.gap(0)), "the other makes way: {}", f.gap(0));
}

#[test]
fn the_computer_finishes_a_match() {
    let mut f = duel(vec![square(6., 6.)], false);
    let mut cpu = [Cpu::new(1, 1), Cpu::new(2, 1)];
    for _ in 0..60 * 60 * 6 {
        let pads = [cpu[0].pad(&f, 0), cpu[1].pad(&f, 1), 0, 0];
        f.tick(pads);
        assert!(f.players.iter().all(|p| p.pos().is_finite() && p.pos().abs().max_element() < 6.));
        if f.finished() {
            return;
        }
    }
    panic!("no winner: {:?}", f.wins);
}

#[test]
fn groups_of_four_finish_and_spare_their_own() {
    for mode in [Mode::Teams, Mode::Free] {
        // The same pads give the same fight, as online play needs.
        let play = || {
            let mut f = fight(mode, 4, vec![square(6., 6.)], false);
            let mut cpu = [1, 2, 3, 4].map(|n| Cpu::new(n, 1));
            for _ in 0..60 * 60 * 6 {
                let pads = [0, 1, 2, 3].map(|i| cpu[i].pad(&f, i));
                f.tick(pads);
                assert!(f.players.iter().all(|p| p.pos().is_finite() && p.pos().abs().max_element() < 6.));
                assert!((0..4).all(|i| f.players[f.foe(i)].team != f.players[i].team));
                if f.finished() {
                    return (f.hash(), f.champion());
                }
            }
            panic!("no winner: {:?}", f.wins);
        };
        assert_eq!(play(), play());
    }
}

#[test]
fn a_friend_is_not_struck() {
    let mut f = fight(Mode::Teams, 4, vec![square(6., 6.)], true);
    for (p, x) in f.players.iter_mut().zip([-0.4, 0.4, 3., 4.]) {
        (p.base, p.turn) = (Vec2::new(x, 0.), std::f32::consts::FRAC_PI_2);
    }
    f.tick([1, 0, 0, 0]);
    run(&mut f, 24, [0; 2]);
    assert_eq!((f.players[1].hp, f.players[1].act), (fight::HP, Act::Stand));
}

#[test]
fn the_secret_technique_costs_a_level() {
    let hit = |power| {
        let mut f = close();
        f.rules.practice = false;
        f.players[0].power = power;
        f.tick([12, 0, 0, 0]);
        run(&mut f, 24, [0; 2]);
        (f.players[1].hp, f.players[1].act, f.players[0].power)
    };
    let (weak, _, _) = hit(0);
    let (hp, act, power) = hit(LEVEL);
    assert_eq!((act, power), (Act::Fall, 0));
    assert!(hp < weak, "{hp} {weak}");
}

thread_local! {
    /// The lowest point of the meshes sent since it was set.
    static LOW: std::cell::Cell<f32> = const { std::cell::Cell::new(9.) };
}

/// The game with the pak's files; nothing is shown.
fn on_pak() -> Option<Garouden> {
    let file = std::fs::File::open(std::env::var_os("OK_GAROUDEN_PAK")?).unwrap();
    let mut pak = kumite_pak::Pak::open(std::io::BufReader::new(file)).unwrap();
    sdk::set_handler(move |call| match call {
        Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        Call::MusicFile(m) => pak.exists(m.path).then(Vec::new),
        Call::Mesh { vertices, .. } | Call::MeshMove { vertices, .. } => {
            assert!(vertices.as_chunks::<4>().0.iter().all(|v| f32::from_le_bytes(*v).is_finite()));
            let (heights, _) = vertices.as_chunks::<{ size_of::<sdk::scene::Vertex>() }>();
            let least = heights.iter().map(|v| f32::from_le_bytes([v[4], v[5], v[6], v[7]])).fold(9., f32::min);
            LOW.with(|l| l.set(l.get().min(least)));
            Some(vec![])
        }
        Call::Exit(e) | Call::Log(e) => panic!("{e}"),
        _ => Some(vec![]),
    });
    Some(Garouden::open().unwrap())
}

/// A share of the fighters, so the shares run at the same time.
fn fighters(share: usize) {
    let Some(mut g) = on_pak() else { return };
    assert_eq!((g.index.fighters.len(), g.index.arenas.len()), (41, 24));
    for id in (0..41).filter(|i| i % 4 == share) {
        let name = g.index.fighters[id].name();
        assert_ne!(name, "?");
        for costume in 0..g.index.fighters[id].costumes.len() {
            g.picks[0] = Pick { id, costume };
            g.pictures().unwrap();
            g.view.load(0, &g.index.fighters[id], costume).unwrap();
        }
        let m = g.view.fighters[0].as_mut().unwrap();
        let kit = Kit::new(m).unwrap();
        println!("{name}: {} throws", kit.throws.len());
        for (way, level) in moves::LEVELS.iter().enumerate() {
            for (b, k) in kit.strikes.iter().map(|k| &k[way]).enumerate() {
                let s = k.strike.unwrap();
                println!("  {b} {level:?} {} {s:?} {}", m.names[k.clip], s.damage());
            }
        }
        assert!(!kit.throws.is_empty(), "{name} throws no one");
        assert!((kit.walk[0].root(1000).y - kit.walk[0].root(0).y) > 1., "{name} walks ahead");
        assert!((kit.walk[1].root(1000).y - kit.walk[1].root(0).y) < -1., "{name} walks back");
        assert!(kit.walk[2].root(1000).x > 0.3 && kit.walk[3].root(1000).x < -0.3, "{name} sidesteps");
        assert!(kit.strikes[0][0].strike.unwrap().level() != Level::Low);
        assert!(kit.fall.iter().flatten().all(|m| m.lying.is_some()), "{name} falls");
        assert!(kit.down[0].lying.unwrap().back && !kit.down[1].lying.unwrap().back);
        let punches: Vec<usize> = kit.strikes[..2].iter().flatten().map(|k| k.clip).collect();
        assert!(punches.iter().any(|c| *c != punches[0]), "{name} has one punch");
        // On the way from standing to lying no bone shrinks, and nobody lies in the floor.
        let [up, down] = [&kit.stand, &kit.down[0]].map(|k| m.world(glam::Mat4::IDENTITY, &[(k.clip, 0.)]).unwrap());
        for (w, whole) in m.bones.blend(&up, &down, 0.5).iter().zip(&up) {
            assert!(w.determinant() > whole.determinant() * 0.95, "{name} shrinks");
        }
        LOW.set(9.);
        m.show(&down).unwrap();
        assert!(LOW.get() > -0.02, "{name} is {} under the floor", -LOW.get());
        for clip in 0..m.names.len() {
            let secs = m.secs(clip).unwrap();
            assert!(m.world(glam::Mat4::IDENTITY, &[(clip, secs / 2.)]).unwrap().iter().all(|w| w.is_finite()));
        }
    }
}
#[test]
fn fighters_1() {
    fighters(0);
}
#[test]
fn fighters_2() {
    fighters(1);
}
#[test]
fn fighters_3() {
    fighters(2);
}
#[test]
fn fighters_4() {
    fighters(3);
}

#[test]
fn a_match_in_every_arena() {
    let Some(mut g) = on_pak() else { return };
    for arena in 0..24 {
        g.course = [Course::Machines, Course::Teams, Course::Free][arena % 3];
        (g.humans, g.arena) = (0, arena);
        g.picks = [arena, 40 - arena, 7, 7].map(|id| Pick { id, costume: 0 });
        g.go(Page::Loading);
        assert!(g.song.is_some(), "{} has a song", g.index.arenas[arena].id);
        for k in 0..900 {
            g.tick(&Input { pads: [u16::from(k == 5); 4], ..Default::default() }).unwrap();
            if k % 10 == 0 {
                g.draw([960., 540.]).unwrap();
            }
        }
        assert_eq!(g.page, Page::Battle);
    }
}

#[test]
fn every_page_has_its_scene_and_leads_on() {
    let Some(mut g) = on_pak() else { return };
    let press = |g: &mut Garouden, keys: &[Key]| {
        for key in keys {
            g.tick(&Input { keys: vec![(0, *key)], ..Default::default() }).unwrap();
            for _ in 0..130 {
                g.tick(&Input::default()).unwrap();
                g.draw([1280., 720.]).unwrap();
            }
        }
    };
    let go = Key::Button(0);
    press(&mut g, &[Key::Start, Key::Down, Key::Up]);
    assert_eq!((g.page, g.row), (Page::Menu, 1));
    press(&mut g, &[go, Key::Up, go]);
    assert_eq!(g.page, Page::Online);
    press(&mut g, &[Key::Back, Key::Up, go]);
    assert_eq!((g.page, g.course), (Page::Select, Course::Free));
    // Through all columns of both pages and back to the first.
    let first = g.picks[0].id;
    press(&mut g, &[Key::Right; 22]);
    assert_eq!(g.picks[0].id, first);
    press(&mut g, &[go; 4]);
    assert_eq!(g.page, Page::Arena);
    press(&mut g, &[go]);
    assert_eq!((g.page, g.fight.as_ref().unwrap().players.len()), (Page::Battle, 4));
    press(&mut g, &[Key::Start, Key::Up, go]);
    assert_eq!(g.page, Page::Menu);
    g.row = 5;
    press(&mut g, &[go, Key::Right, Key::Back]);
    assert_eq!((g.page, g.options[0]), (Page::Menu, 3));
}

#[test]
fn heads_follow_the_opponent() {
    let Some(mut g) = on_pak() else { return };
    for course in [Course::Machines, Course::Teams, Course::Free] {
        (g.course, g.humans, g.arena) = (course, 0, 1);
        g.go(Page::Loading);
        let mut off: [Vec<f32>; 2] = Default::default();
        for _ in 0..2400 {
            g.tick(&Input::default()).unwrap();
            g.draw([960., 540.]).unwrap();
            for [now, own] in g.view.off.iter().flatten() {
                off[0].push(now.to_degrees());
                off[1].push(own.to_degrees());
            }
        }
        let [now, own] = off.map(|mut o| {
            o.sort_by(f32::total_cmp);
            [o[o.len() / 2], o[o.len() * 9 / 10], o[o.len() - 1]]
        });
        println!("{course:?}: {now:.0?} degrees off, {own:.0?} by the motions alone (half, 90%, most)");
        assert!(now[0] < 6. && now[1] < own[1] * 0.75, "{course:?}: {now:?} {own:?}");
    }
}

#[test]
fn bodies_do_not_go_into_each_other() {
    let Some(mut g) = on_pak() else { return };
    // Of every build, in a duel and four at once.
    for (course, ids) in [
        (Course::Machines, [0, 3, 0, 0]),
        (Course::Machines, [35, 36, 0, 0]),
        (Course::Machines, [2, 12, 0, 0]),
        (Course::Machines, [34, 7, 0, 0]),
        (Course::Free, [5, 24, 36, 10]),
    ] {
        (g.course, g.humans, g.arena) = (course, 0, 1);
        g.picks = ids.map(|id| Pick { id, costume: 0 });
        g.go(Page::Loading);
        let mut deep = [const { vec![] }; 2];
        for _ in 0..3000 {
            g.tick(&Input::default()).unwrap();
            g.draw([960., 540.]).unwrap();
            let Some(f) = &g.fight else { continue };
            for i in 0..f.players.len() {
                for j in i + 1..f.players.len() {
                    let (p, q) = (&f.players[i], &f.players[j]);
                    let threw = |a: &fight::Player| matches!(a.act, Act::Throw(_) | Act::Pose);
                    if threw(p) || threw(q) {
                        continue;
                    }
                    // As they are seen, on their way between two motions.
                    let [a, b] = [i, j].map(|i| &g.view.bodies[i]);
                    let way = (q.pos() - p.pos()).normalize_or(Vec2::X);
                    let into = |x, y| body::overlap((a, &f.kits[i].size, x), (b, &f.kits[j].size, y), way, 0.);
                    // A kick may land.
                    let own = |p: &fight::Player| {
                        body::without(p.motion.strike.filter(|_| p.act == Act::Strike).map(|s| s.limb))
                    };
                    deep[0].push(into(own(p), own(q)) * 100.);
                    let calm = |a: Act| matches!(a, Act::Stand | Act::Walk(_) | Act::Guard(_));
                    if calm(p.act) && calm(q.act) {
                        deep[1].push(into(body::ALL, body::ALL) * 100.);
                    }
                }
            }
        }
        let far = deep.map(|mut d| {
            d.sort_by(f32::total_cmp);
            let share = d.iter().filter(|d| **d > 3.).count() * 100 / d.len().max(1);
            (share, d[d.len() * 99 / 100], d[d.len() - 1])
        });
        println!(
            "{course:?} {ids:?}: over 3 cm deep {}% of the time, 99% {:.0} cm, most {:.0} cm; arms {}%, {:.0} cm, {:.0} cm",
            far[0].0, far[0].1, far[0].2, far[1].0, far[1].1, far[1].2
        );
        assert!(far[0].0 <= 10 && far[0].1 < 30. && far[1].0 <= 5, "{course:?} {ids:?}");
    }
}

#[test]
fn blows_reach_whoever_is_touched() {
    let Some(mut g) = on_pak() else { return };
    (g.course, g.arena) = (Course::Machines, 1);
    let count = g.index.fighters.len();
    for id in 0..count {
        g.picks = [id, (id * 7 + 3) % count, 0, 0].map(|id| Pick { id, costume: 0 });
        g.go(Page::Loading);
        while g.fight.is_none() {
            g.tick(&Input::default()).unwrap();
        }
        let kits = g.fight.as_ref().unwrap().kits.clone();
        let rules = Rules { mode: Mode::Duel, goal: 1, seconds: 0, practice: true };
        let mut f = Fight::new(rules, kits, vec![square(9., 9.)]);
        for _ in 0..200 {
            f.tick([RIGHT, LEFT, 0, 0]);
        }
        // Pressed together they stand, and do not tremble between steps.
        let start = f.players[0].serial;
        let mut most = 0f32;
        for _ in 0..240 {
            let gap = f.gap(0);
            f.tick([RIGHT, LEFT, 0, 0]);
            most = most.max((f.gap(0) - gap).abs());
        }
        let steps = f.players[0].serial - start;
        assert!(steps <= 20 && most < 0.1, "{id}: {steps} steps, {most} m at once");
        assert!((0.8..1.5).contains(&f.gap(0)), "{id}: {} apart", f.gap(0));
        let stand = (f.players.clone(), f.kits.clone());
        for pad in [1, 2, 4, 8].into_iter().flat_map(|b| [b, b | RIGHT, b | DOWN]).chain([3]) {
            (f.players, f.kits) = stand.clone();
            let mut hit = false;
            for t in 0..60 {
                f.tick([if t < 3 { pad } else { 0 }, 0, 0, 0]);
                hit |= matches!(f.players[1].act, Act::Hurt | Act::Fall | Act::Block | Act::Throw(_));
            }
            assert!(hit, "{} misses with {pad} from {:.2}", g.index.fighters[id].name(), f.gap(0));
        }
    }
}
