//! 足から体を出す試し（src/footing.rs）を、棒人形のページにして標準出力へ出す。
//! `cargo run -q --example footing > <一時ファイル>.html`。`numbers` を付けると、ページの代わりに数字を出す。
//! `compare` を付けると、同じ足の着き方を今のプレーの再生に渡した人を、横に並べる。
//! その後ろに「秒,速さ,向き」を並べると、決まった動きの代わりに、それをする（例: `numbers 0.5,1.3,0 3,0,0`）。
//! `jump` は、走って跳んで打って降りる人を、今のプレーの再生と並べる。`speeds` は、助走の速さを変えた 3 人を並べる。
//! `guard` は、相手を向いたまま動く守りを、今のプレーが点の動きから足を決めた人と並べる。
//! `duel` は、走り込んで打つ攻めと、付いていく守りを、今のプレーの再生と並べる。`duels` は、その間と速さの数字を出す。
//! `jumps` は、助走の速さごとの、跳んだ高さなどの数字を出す。どれも、後ろに助走の速さを並べられる（例: `jump 3.5`）。

use handball4agents::footing::{Eyes, Guard, Mover, Script, Shot, Walk, Wish, walk};
use handball4agents::gait;
use handball4agents::play;
use handball4agents::pose::Motion;
use handball4agents::scene::Person;
use handball4agents::steps;
use handball4agents::viewer::{Alone, FRAMES_PER_SECOND, alone_html};

/// 並べる人を横へ離す幅（m）。
const APART: f64 = 2.5;
/// 人の身長（m）。
const HEIGHT: f64 = 1.85;
/// 跳んで打つ人の、助走の速さ（m/秒）。`speeds` は 3 人を並べ、`jump` は一番速い人を見せる。
const RUN_UPS: [f64; 3] = [2.5, 3.5, 4.5];
/// 跳んで打つ人が踏み切る、ゴールまでの長さ（m）と、見せる長さ（踏み切る足が着く前と後。秒）。
const TAKEOFF: f64 = 8.0;
const SHOWN: [f64; 2] = [2.2, 3.3];
const JUMP_TITLE: &str = "走って、跳んで打って、降りる";

/// 同じ足の着き方を、プレーの再生（先に足を決めて、腰を足の上に通す）に渡した動き。
fn as_play(walked: &Walk, count: usize) -> Vec<Alone> {
    const TOE_TO_ANKLE: f64 = 0.22;
    let end = walked.duration();
    let feet: Vec<_> = walked
        .contacts
        .iter()
        .filter(|c| c.down < end)
        .map(|c| {
            let (sin, cos) = c.deg.to_radians().sin_cos();
            let toe = [
                c.spot[0] + TOE_TO_ANKLE * cos,
                c.spot[1] + TOE_TO_ANKLE * sin + APART,
            ];
            serde_json::json!({
                "foot": (["left", "right"][c.side]), "toe": toe, "deg": c.deg,
                "down": c.down, "up": c.up.min(end),
            })
        })
        .collect();
    let throw = walked.throw.as_ref();
    let moved = |p: [f64; 3]| [p[0], p[1] + APART, p[2]];
    // 投げる間の胸の向きは、プレーの再生が自分で出す。
    let throwing = throw.map_or(f64::INFINITY..f64::INFINITY, |s| s.plant..s.landing + 0.3);
    // プレーの再生は角度をそのままつなぐので、±180 度をまたいでも続いた角度で渡す。
    let mut deg = walked.sample(0.0).facing;
    let facing: Vec<_> = (0..=(end * 10.0) as usize)
        .filter_map(|n| {
            let at = n as f64 / 10.0;
            deg += (walked.sample(at).facing - deg + 540.0).rem_euclid(360.0) - 180.0;
            let told = !throwing.contains(&at);
            told.then(|| serde_json::json!({ "deg": deg, "at": at }))
        })
        .collect();
    let ball = |t: f64| walked.ball(t).map(moved);
    let balls = || (0..=count).map(|n| n as f64 / FRAMES_PER_SECOND);
    let passed = balls().find(|t| ball(*t).is_some());
    let actions = throw.map(|s| {
        let pose = s.as_play().release_pose;
        let arrives = |t: &f64| ball(*t).is_some_and(|b| b[0] >= s.aim[0]);
        serde_json::json!([
            { "id": "goal", "type": "ball_in_goal", "goal": "black", "at": balls().find(arrives) },
            { "id": "catch", "type": "catch", "by": "white:1", "at": s.caught, "point": ball(s.caught) },
            {
                "id": "shot", "type": "throw", "by": "white:1", "to": "goal", "aim": moved(s.aim),
                "draw": s.as_play().draw, "swing": s.as_play().swing, "release": s.release,
                "draw_path": "circle", "jump_height": gait::jump::HEIGHT,
                "release_pose": {
                    "arm_up": pose.arm_up, "trunk_forward": pose.trunk_forward, "trunk_side": pose.trunk_side,
                },
            },
        ])
    });
    let text = serde_json::json!({
        "format": 1,
        "title": "",
        "state": { "period": "second_half", "remaining_seconds": 900, "ball": { "possession": "white" } },
        "people": { "white:1": { "height": HEIGHT, "feet": feet, "facing": facing } },
        "actions": actions.unwrap_or_else(|| serde_json::json!([])),
        "ball_from": passed.map(|at| serde_json::json!({ "at": at, "point": ball(at) })),
    });
    let parsed = play::parse(&text.to_string()).expect("足の着き方がプレーとして読める");
    let motion = Motion::new(&parsed);
    let who = *parsed.people.keys().next().expect("1 人いる");
    replayed(&motion, who, count)
}

/// プレーの再生から取り出した 1 人と、ボール。
fn replayed(motion: &Motion, who: Person, count: usize) -> Vec<Alone> {
    (0..=count)
        .map(|n| {
            let mut frame = motion.at(n as f64 / FRAMES_PER_SECOND);
            let ball = frame.ball;
            let body = frame.people.remove(&who).expect("その人のコマ");
            Alone { body, ball }
        })
        .collect()
}

/// 足から体を出した動き。
fn as_walked(walked: &Walk, count: usize) -> Vec<Alone> {
    (0..=count)
        .map(|n| {
            let t = n as f64 / FRAMES_PER_SECOND;
            let (body, ball) = (walked.joints(t), walked.ball(t));
            Alone { body, ball }
        })
        .collect()
}

/// `speed` で助走し、ゴールから `TAKEOFF` の所で踏み切って打つ人。
fn shoots(speed: f64, lane: f64) -> Walk {
    let from = |start: f64| {
        let run = Wish {
            at: 0.3,
            speed,
            deg: 0.0,
            watch: None,
        };
        let shot = Shot {
            at: 2.6,
            hand: 1,
            aim: [40.0, lane.clamp(8.8, 11.2), 0.5],
        };
        walk(&Script {
            height: HEIGHT,
            start: [start, lane],
            facing: 0.0,
            wishes: vec![run],
            shot: Some(shot),
            duration: 8.0,
        })
    };
    let start = 20.0;
    let tried = from(start);
    let plant = tried.sample(planted(&tried)).at[0];
    from(start + 40.0 - TAKEOFF - plant)
}

/// 踏み切る足が着く時刻。
fn planted(w: &Walk) -> f64 {
    w.throw.expect("跳んで打つ").plant
}

/// 踏み切る足が着く時をそろえて、見せる所だけにする。
fn shown(w: &Walk, mut frames: Vec<Alone>) -> Vec<Alone> {
    let plant = planted(w);
    let [from, to] = [-SHOWN[0], SHOWN[1]].map(|t| ((plant + t) * FRAMES_PER_SECOND) as usize);
    frames.truncate(to + 1);
    frames.split_off(from)
}

/// 走って跳んで打つ人を、今のプレーの再生と並べるページ。
fn jump_page(speed: f64) -> String {
    let w = shoots(speed, 10.0 - APART / 2.0);
    let count = (w.duration() * FRAMES_PER_SECOND) as usize;
    let people = [
        ("新しい作り方", shown(&w, as_walked(&w, count))),
        ("今の作り方", shown(&w, as_play(&w, count))),
    ];
    let s = w.throw.expect("跳んで打つ");
    let marks = [
        ("受ける", s.caught),
        ("踏み切る足が着く", s.plant),
        ("床を離れる", s.takeoff),
        ("放す", s.release),
        ("降りる", s.landing),
    ];
    let marks = marks.map(|(name, at)| (name, at - s.plant + SHOWN[0]));
    alone_html(JUMP_TITLE, &marks, &people, &[])
}

/// 助走の速さだけを変えた人を並べるページ。
fn speeds_page(speeds: &[f64]) -> String {
    let first = 10.0 - (speeds.len() - 1) as f64 * APART / 2.0;
    let lanes = (0..).map(|n| first + f64::from(n) * APART);
    let mut people: Vec<_> = speeds
        .iter()
        .zip(lanes)
        .map(|(speed, lane)| {
            let w = shoots(*speed, lane);
            let high = w.jumped().expect("跳んで降りる");
            let count = (w.duration() * FRAMES_PER_SECOND) as usize;
            let name = format!("{speed} m/秒（{high:.2} m 跳ぶ）");
            (name, shown(&w, as_walked(&w, count)))
        })
        .collect();
    // ページは最初の人を追うので、真ん中の人を先にする。
    let middle = people.len() / 2;
    people.swap(0, middle);
    alone_html(JUMP_TITLE, &[("踏み切る足が着く", SHOWN[0])], &people, &[])
}

/// 助走の速さごとの、跳び方の数字。
fn jump_numbers(speeds: &[f64]) {
    for speed in speeds {
        let w = shoots(*speed, 10.0);
        let [leap, land] = w.leap().expect("跳んで降りる");
        let (on, off, down) = (w.sample(leap.down), w.sample(leap.up), w.sample(land.down));
        let after = w.contacts.iter().filter(|c| c.down > leap.up).count();
        let stood = w.sample(w.duration()).at[0] - down.at[0];
        println!(
            "助走 {:.2} m/秒: 床に着いている {:.2} 秒・高さ {:.2} m・宙で {:.2} 秒・{:.2} m 進む・離れる時 {:.2} m/秒・降りて {after} 歩と {stood:.2} m で止まる",
            on.velocity[0],
            leap.up - leap.down,
            w.jumped().expect("跳んで降りる"),
            land.down - leap.up,
            down.at[0] - off.at[0],
            off.velocity[0],
        );
    }
}

/// 守る人が立つ所と、ボールを持って立っている相手の所。守るゴールは、40 m の側。
const GUARD: [f64; 2] = [32.5, 10.0];
const FOE: [f64; 2] = [27.5, 10.0];

/// 守る人の動き。相手を向いたまま、ゴールから見て右へ寄り、下がり、詰めて止まる。最後は、間に合わない速さで左へ。
fn guarding() -> Vec<(&'static str, Wish)> {
    let list = [
        ("構える", 0.0, 0.0, 0.0),
        ("横へ寄る", 0.8, 2.5, 90.0),
        ("後ろへ下がる", 2.2, 2.5, 0.0),
        ("前へ詰める", 3.4, 3.0, 180.0),
        ("止まる", 4.6, 0.0, 0.0),
        ("間に合わないので走る", 6.2, 4.5, -90.0),
        ("また相手を向く", 7.9, 0.0, 0.0),
    ];
    told(&list, Some(FOE))
}

/// 「名前・秒・速さ・向き」の並びから、名前の付いた、したいこと。
fn told(
    list: &[(&'static str, f64, f64, f64)],
    watch: Option<[f64; 2]>,
) -> Vec<(&'static str, Wish)> {
    let wish = |&(name, at, speed, deg)| {
        let wish = Wish {
            at,
            speed,
            deg,
            watch,
        };
        (name, wish)
    };
    list.iter().map(wish).collect()
}

fn guards() -> Walk {
    walk(&Script {
        height: HEIGHT,
        start: GUARD,
        facing: 180.0,
        wishes: guarding().into_iter().map(|(_, w)| w).collect(),
        shot: None,
        duration: 9.9,
    })
}

/// 同じ道筋を `aside` だけ横へずらし、点の動きとして渡して、今のプレーが足と体を決めた守りと、その相手。
fn as_dots(walked: &Walk, aside: f64, count: usize) -> [Vec<Alone>; 2] {
    const EVERY: f64 = 0.04;
    let points = (walked.duration() / EVERY) as usize;
    let moved = |[x, y]: [f64; 2]| [x, y + aside];
    let here: Vec<_> = (0..=points)
        .map(|n| moved(walked.sample(n as f64 * EVERY).at))
        .collect();
    let [guard, foe] = ["black:4", "white:4"];
    let dots = serde_json::json!({
        "title": "", "every": EVERY, "attack": "white", "goal": [40.0, 10.0], "holder": foe,
        "people": { foe: (vec![moved(FOE); points + 1]), guard: here },
        "passes": [],
    });
    replayed_dots(&dots, [guard, foe], count)
}

/// 点の動きを、今のプレーの作り方で動かした、守りと相手。ボールは、相手と一緒に描く。
fn replayed_dots(dots: &serde_json::Value, pair: [&str; 2], count: usize) -> [Vec<Alone>; 2] {
    let dots = steps::parse(&dots.to_string()).expect("点の動きとして読める");
    let parsed = play::parse(&dots.play().to_string()).expect("プレーとして読める");
    let motion = Motion::new(&parsed);
    let [mut guard, foe] = pair.map(|who| replayed(&motion, who.parse().expect("人の名前"), count));
    guard.iter_mut().for_each(|frame| frame.ball = None);
    [guard, foe]
}

/// 相手を向いたまま動く守りを、今のプレーが足を決めた守りと並べるページ。
fn guard_page() -> String {
    const APART: f64 = 3.0;
    let w = guards();
    let count = (w.duration() * FRAMES_PER_SECOND) as usize - 5;
    let [_, foe] = as_dots(&w, 0.0, count);
    let [guard, other] = as_dots(&w, APART, count);
    let people = [
        ("新しい作り方", as_walked(&w, count)),
        ("今の作り方", guard),
    ];
    let foes = [("相手", foe), ("相手", other)];
    let marks: Vec<_> = guarding().iter().map(|(n, w)| (*n, w.at)).collect();
    alone_html("相手を向いたまま動く守り", &marks, &people, &foes)
}

type Point = [f64; 2];

fn plus(a: Point, b: Point, k: f64) -> Point {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}

fn minus(a: Point, b: Point) -> Point {
    plus(a, b, -1.0)
}

fn far(v: Point) -> f64 {
    v[0].hypot(v[1])
}

/// 長さを `most` までにする。
fn within(v: Point, most: f64) -> Point {
    plus([0.0; 2], v, most / far(v).max(most))
}

/// 横へ動いてから斜めに走り込み、逆へ切り返して、跳んで打つ。
fn rushing() -> Vec<(&'static str, Wish)> {
    let list = [
        ("攻めが横へ動く", 0.5, 2.6, -70.0),
        ("斜めに走り込む", 1.4, 4.5, 40.0),
        ("逆へ切り返す", 2.2, 4.5, -55.0),
        ("守りの脇を抜ける", 2.8, 4.8, 12.0),
    ];
    told(&list, None)
}

/// `lane` を真ん中とするゴールへ、走り込んで打つ攻め。
fn rusher(lane: f64) -> Walk {
    walk(&Script {
        height: HEIGHT,
        start: [26.5, lane + 2.0],
        facing: 0.0,
        wishes: rushing().into_iter().map(|(_, w)| w).collect(),
        shot: Some(Shot {
            at: 2.75,
            hand: 1,
            aim: [40.0, lane.clamp(8.8, 11.2), 0.5],
        }),
        duration: 6.0,
    })
}

/// 守りの 1 刻みごとの、攻めの所。打ち終わったと守りが気づいた後は、`true` が付く。
fn watched(foe: &Walk) -> impl Iterator<Item = (Point, bool)> {
    let over = foe.throw.expect("跳んで打つ").release + 0.2;
    let count = (foe.duration() / Mover::STEP) as usize;
    let times = (0..count).map(|n| n as f64 * Mover::STEP);
    times.map(move |t| (foe.sample(t).at, t >= over))
}

/// 守りが始めに立つ所と、その後ろのゴールの真ん中。
fn posted(foe: &Walk, lane: f64) -> [Point; 2] {
    let goal = [40.0, lane];
    let start = Eyes::new(goal).see(foe.sample(0.0).at, goal).place;
    [start, goal]
}

/// 攻めに付いていく守り。
fn follower(foe: &Walk, lane: f64) -> Walk {
    let [start, goal] = posted(foe, lane);
    let mut guard = Guard::new(HEIGHT, start, goal);
    for (here, over) in watched(foe) {
        if over {
            guard.rest(here);
        } else {
            guard.step(here);
        }
    }
    guard.finish()
}

/// 同じ行き先へ、並びの守りの踏み出し方（src/dots/defense.rs）で動かした、守りの点。
fn dotted(foe: &Walk, lane: f64) -> Vec<Point> {
    /// 行き先との違いの無くし方（1/秒）・踏み出しの強さの限り（m/秒²）・速さの限り（m/秒）。
    const QUICK: f64 = 3.0;
    const PUSH: f64 = 5.4;
    const RUN: f64 = 3.0;
    /// ぶつかった 2 人の間（m）。
    const BODY: f64 = 0.4;
    let [mut at, goal] = posted(foe, lane);
    let mut eyes = Eyes::new(goal);
    let mut v = [0.0; 2];
    let mut dots = vec![at];
    for (here, over) in watched(foe) {
        let seen = eyes.see(here, at);
        let (gap, drift) = if over {
            ([0.0; 2], [0.0; 2])
        } else {
            (minus(seen.place, at), seen.drift)
        };
        let push = plus([0.0; 2], gap, QUICK * QUICK);
        let push = within(plus(push, minus(drift, v), 2.0 * QUICK), PUSH);
        v = within(plus(v, push, Mover::STEP), RUN);
        at = plus(at, v, Mover::STEP);
        // ぶつかった守りは、押されて離れる。
        let off = minus(at, here);
        if far(off) < BODY {
            at = plus(here, off, BODY / far(off));
        }
        dots.push(at);
    }
    dots
}

/// 同じ 1 対 1 を、点の動きとして渡して、今のプレーが足と体を決めた守りと攻め。
fn duel_as_dots(walked: &Walk, guard_at: &[Point], count: usize) -> [Vec<Alone>; 2] {
    const EVERY: f64 = 0.04;
    let points = (walked.duration() / EVERY) as usize;
    let times = || (0..=points).map(|n| n as f64 * EVERY);
    let s = walked.throw.expect("跳んで打つ");
    let ball = |t: &f64| walked.ball(*t);
    let balls = || (0..=count).map(|n| n as f64 / FRAMES_PER_SECOND);
    let pass = balls().find(|t| ball(t).is_some()).expect("パスが来る");
    let stood = |t: f64| guard_at[(t / Mover::STEP).round() as usize];
    // 守りはボールを持つ人を向くので、出す人を、守りから見て攻めの後ろに置く。
    let caught = walked.sample(s.caught).at;
    let behind = minus(caught, stood(s.caught));
    let passer = plus(caught, behind, 5.0 / far(behind));
    let ends = balls().find(|t| ball(t).is_some_and(|b| b[0] >= s.aim[0]));
    let [guard, foe, feeder] = ["black:4", "white:4", "white:2"];
    let dots = serde_json::json!({
        "title": "", "every": EVERY, "attack": "white", "goal": [40.0, 10.0], "holder": feeder,
        "people": {
            foe: times().map(|t| walked.sample(t).at).collect::<Vec<_>>(),
            guard: times().map(stood).collect::<Vec<_>>(),
            feeder: vec![passer; points + 1],
        },
        "passes": [{ "by": feeder, "to": foe, "release": pass, "catch": s.caught }],
        "shots": [{
            "by": foe, "release": s.release, "aim": s.aim, "ends": ends.expect("ゴールに入る"),
            "leap": { "takeoff": s.takeoff, "landing": s.landing },
        }],
    });
    let [guard, mut foe] = replayed_dots(&dots, [guard, foe], count);
    // 出す人は描かないので、ボールは、パスが放されてから描く。
    let hidden = (pass * FRAMES_PER_SECOND) as usize;
    foe[..hidden].iter_mut().for_each(|frame| frame.ball = None);
    [guard, foe]
}

/// 1 対 1 を、今のプレーの作り方と並べるページ。
fn duel_page() -> String {
    const APART: f64 = 4.5;
    let [lane, other] = [-0.5, 0.5].map(|aside| 10.0 + aside * APART);
    let (new, old) = (rusher(lane), rusher(other));
    let count = (new.duration() * FRAMES_PER_SECOND) as usize - 5;
    let [guard, foe] = duel_as_dots(&old, &dotted(&old, other), count);
    let people = [
        (
            "守り・新しい作り方",
            as_walked(&follower(&new, lane), count),
        ),
        ("守り・今の作り方", guard),
    ];
    let foes = [("攻め", as_walked(&new, count)), ("攻め", foe)];
    let s = new.throw.expect("跳んで打つ");
    let mut marks: Vec<_> = rushing().iter().map(|(n, w)| (*n, w.at)).collect();
    marks.extend([("床を離れる", s.takeoff), ("放す", s.release)]);
    alone_html("攻めと守りの 1 対 1", &marks, &people, &foes)
}

/// 1 対 1 の、0.2 秒ごとの速さと間。
fn duel_numbers() {
    let rusher = rusher(10.0);
    let (follower, dotted) = (follower(&rusher, 10.0), dotted(&rusher, 10.0));
    for n in 0..=(rusher.duration() * 5.0) as usize {
        let t = n as f64 / 5.0;
        let (foe, guard) = (rusher.sample(t), follower.sample(t));
        println!(
            "{t:.1} 秒 攻め [{:.2}, {:.2}] {:.1} m/秒・守り [{:.2}, {:.2}] {:.1} m/秒（{}）・間 {:.2} m（今の作り方 {:.2} m）",
            foe.at[0],
            foe.at[1],
            far(foe.velocity),
            guard.at[0],
            guard.at[1],
            far(guard.velocity),
            if guard.square {
                "向いたまま"
            } else {
                "走る"
            },
            far(minus(foe.at, guard.at)),
            far(minus(foe.at, dotted[(t / Mover::STEP).round() as usize])),
        );
    }
}

/// 見せる動き。
fn story() -> Vec<(String, Wish)> {
    [
        ("走り出す", 0.6, 5.0, 0.0),
        ("止まる", 2.6, 0.0, 0.0),
        ("また走り出す", 4.4, 4.5, 0.0),
        ("斜めへ切り返す", 6.1, 4.5, -60.0),
        ("真後ろへ切り返す", 7.8, 4.5, 120.0),
        ("また止まる", 10.0, 0.0, 0.0),
        ("歩く", 11.6, 1.3, 120.0),
        ("歩きから走る", 14.2, 4.5, 120.0),
    ]
    .map(|(name, at, speed, deg)| {
        (
            name.to_owned(),
            Wish {
                at,
                speed,
                deg,
                watch: None,
            },
        )
    })
    .into()
}

/// 「秒,速さ,向き」から、したいこと 1 つ。
fn named(text: &str) -> (String, Wish) {
    let n: Vec<f64> = text.split(',').filter_map(|n| n.parse().ok()).collect();
    let (at, speed, deg, watch) = match n[..] {
        [at, speed, deg] => (at, speed, deg, None),
        [at, speed, deg, x, y] => (at, speed, deg, Some([x, y])),
        _ => panic!("{text}: 「秒,速さ,向き」か「秒,速さ,向き,相手の x,相手の y」で書く"),
    };
    let wish = Wish {
        at,
        speed,
        deg,
        watch,
    };
    (format!("{at} 秒"), wish)
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode == "duel" {
        println!("{}", duel_page());
        return;
    }
    if mode == "duels" {
        duel_numbers();
        return;
    }
    if mode == "guard" {
        println!("{}", guard_page());
        return;
    }
    if let "jump" | "speeds" | "jumps" = mode.as_str() {
        let given = std::env::args().skip(2);
        let given: Vec<f64> = given.filter_map(|n| n.parse().ok()).collect();
        match (mode.as_str(), &given[..]) {
            ("jump", []) => println!("{}", jump_page(RUN_UPS[2])),
            ("jump", given) => println!("{}", jump_page(given[0])),
            ("speeds", []) => println!("{}", speeds_page(&RUN_UPS)),
            ("speeds", given) => println!("{}", speeds_page(given)),
            (_, []) => jump_numbers(&[2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5]),
            (_, given) => jump_numbers(given),
        }
        return;
    }
    let wishes = match &std::env::args().skip(2).collect::<Vec<_>>()[..] {
        [] => story(),
        given => given.iter().map(|text| named(text)).collect(),
    };
    let script = Script {
        height: HEIGHT,
        start: [6.0, 12.0],
        facing: 0.0,
        duration: wishes.last().map_or(0.0, |(_, w)| w.at) + 2.0,
        wishes: wishes.iter().map(|(_, w)| *w).collect(),
        shot: None,
    };
    let walked = walk(&script);
    if mode == "numbers" {
        for c in &walked.contacts {
            let body = walked.sample(c.down);
            let ahead = (c.spot[0] - body.at[0]).hypot(c.spot[1] - body.at[1]);
            let side = ["左", "右"][c.side];
            println!(
                "{side} {:.2}〜{:.2} 秒 [{:.2}, {:.2}] 体から {ahead:.2} m",
                c.down, c.up, c.spot[0], c.spot[1]
            );
        }
        for n in 0..=(walked.duration() * 10.0) as usize {
            let t = n as f64 / 10.0;
            let s = walked.sample(t);
            let speed = s.velocity[0].hypot(s.velocity[1]);
            let way = s.velocity[1].atan2(s.velocity[0]).to_degrees();
            println!(
                "{t:.1} 秒 [{:.2}, {:.2}] {speed:.2} m/秒 {way:.0} 度 腰 {:.2} m",
                s.at[0], s.at[1], s.height
            );
        }
        return;
    }
    let count = (walked.duration() * FRAMES_PER_SECOND).round() as usize;
    let frames = as_walked(&walked, count);
    let marks: Vec<_> = wishes.iter().map(|(n, w)| (n.as_str(), w.at)).collect();
    let title = "足から体を出す試し";
    let mut people = vec![("新しい作り方", frames)];
    if mode == "compare" {
        people.push(("今の作り方", as_play(&walked, count)));
    }
    println!("{}", alone_html(title, &marks, &people, &[]));
}
