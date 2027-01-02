//! 並びと決まった動きから計算した点の動きが、守りの並び・動き・歩数のどの組み合わせでも、棒人形になって裁けることと、
//! 図の操作が書き方どおりに効くことを確かめる。

use handball4agents::court::{End, Point};
use handball4agents::dots::{Floor, Order, Side, Watching};
use handball4agents::formation::Formations;
use handball4agents::gait::jump;
use handball4agents::play::{self, Kind, Play, Point3, Sign, Target};
use handball4agents::play_scene::TimedEvent;
use handball4agents::pose::{Joints, Motion};
use handball4agents::saving::{self, Cue, Form};
use handball4agents::scene::{Event, Id, Person, Team};
use handball4agents::steps::{Dots, Ending, Stop};
use handball4agents::{formation, moves, play_scene, steps, touch};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::LazyLock;

const DEFENSE: &str = include_str!("../formations/defense.json");
const ATTACK: &str = include_str!("../formations/attack.json");
const MOVES: &str = include_str!("../formations/moves.json");
const TICK: f64 = 1.0 / 60.0;
/// 攻めの人の、背番号の順（2 番から）。
const NAMES: [&str; 6] = ["LW", "LB", "CB", "RB", "RW", "PV"];
const CORNERS: [&str; 4] = ["far_low", "far_high", "near_low", "near_high"];

/// 点の計算と棒人形で、足の所がずれる分（m）。
const SLIP: f64 = 0.07;

/// 動きに書いた名前の人の、背番号。
fn number(name: &String) -> u8 {
    NAMES.iter().position(|n| n == name).unwrap() as u8 + 2
}

fn read() -> (Formations, Formations, Vec<moves::CastMove>) {
    let attack = formation::parse(ATTACK).unwrap();
    let moves = moves::cast_all(&moves::parse(MOVES).unwrap(), &attack).unwrap();
    (formation::parse(DEFENSE).unwrap(), attack, moves)
}

fn floor() -> Floor {
    floor_with(ATTACK)
}

/// 同じ図で、攻めの並びの JSON だけを替えたもの。
fn floor_with(attack: &str) -> Floor {
    let (defense, _, moves) = read();
    Floor::new(vec![defense, formation::parse(attack).unwrap()], moves).unwrap()
}

/// バックが、前へ出た守りのすぐ前に立つ図。走り込む長さが無く、つかまれることがある。
fn close() -> Floor {
    let near = ATTACK
        .replace("[12.9,", "[10.4,")
        .replace("[13.4,", "[10.4,");
    floor_with(&near)
}

/// `by` の相手の、キーパーを除く 6 人の動き。
fn foes(dots: &Dots, by: Person) -> impl Iterator<Item = &Vec<[f64; 2]>> {
    let people = dots.people.iter();
    let foes = people.filter(move |(p, _)| p.team != by.team && p.id != Id::Player(1));
    foes.map(|(_, path)| path)
}

fn order(value: Value) -> Order {
    serde_json::from_value(value).unwrap()
}

fn formation_of(side: &str, name: &str) -> Order {
    order(json!({"do": "formation", "side": side, "name": name}))
}

fn move_of(name: &str) -> Order {
    order(json!({"do": "move", "name": name}))
}

/// 守っていた側も、同じ動きで返す。
fn round_of(name: &str) -> Order {
    order(json!({"do": "move", "name": name, "back": true}))
}

/// パスを回している図。
fn passing() -> Floor {
    static PASSING: LazyLock<Floor> = LazyLock::new(|| {
        let mut floor = floor();
        floor.foresee(&Order::Circulate).unwrap();
        floor
    });
    PASSING.clone()
}

/// 打つ人が狙う所と、キーパーが手を出す側を選んだ図。
fn facing(aim: &str, guard: &str) -> Floor {
    let mut floor = passing();
    face(&mut floor, aim, guard);
    floor
}

fn half(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}

fn face(floor: &mut Floor, aim: &str, guard: &str) {
    for (what, to) in [("aim", aim), ("guard", guard)] {
        floor.order(&order(json!({"do": what, "to": to}))).unwrap();
    }
}

/// 跳んだ守りに当たった後が、ひととおり出る図と動き。キーパーには、止めないように、ほかの隅へ手を出させる。
fn blockable(moves: &[moves::CastMove]) -> impl Iterator<Item = (Floor, &moves::CastMove, String)> {
    static ALL: LazyLock<Vec<(Floor, u8)>> = LazyLock::new(|| {
        let lined = circulating().map(|(mut floor, steps, _)| {
            floor.foresee(&formation_of("attack", "2-4")).unwrap();
            (floor, steps)
        });
        lined.collect()
    });
    ALL.iter().flat_map(move |(warm, steps)| {
        moves.iter().flat_map(move |m| {
            CORNERS.into_iter().map(move |aim| {
                let mut floor = warm.clone();
                let guard = if aim == "far_low" {
                    "near_low"
                } else {
                    "far_low"
                };
                face(&mut floor, aim, guard);
                (floor, m, format!("{aim}・{steps} 歩"))
            })
        })
    })
}

/// `blockable` のうち、最初のシュートの後がスローインになるもの。
static THROWN_IN: LazyLock<Vec<(Dots, String)>> = LazyLock::new(|| {
    let (.., moves) = read();
    let all = blockable(&moves).map(|(mut floor, m, how)| {
        let dots = floor.foresee(&move_of(&m.name)).unwrap();
        let at = format!("{}・{how}", dots.title);
        (dots, at)
    });
    let thrown_in = |s: &steps::Shot| After::of(s) == After::ThrowIn;
    all.filter(|(dots, _)| dots.shots.first().is_some_and(thrown_in))
        .collect()
});

/// 人が 1 コマ（0.04 秒）で動ける長さ（m）。
const ONE_FRAME: f64 = 0.4;

#[test]
fn moves_in_a_row_make_one_unbroken_run() {
    let mut floor = passing();
    let lap = [
        formation_of("defense", "6-0"),
        order(json!({"do": "aim", "to": "near_high"})),
        order(json!({"do": "guard", "to": "far_low"})),
        move_of("ユーゴ（左バックに預ける）"),
        formation_of("defense", "3-2-1"),
        order(json!({"do": "guard", "to": "near_high"})),
        move_of("すぐ打つ（センター）"),
    ];
    let dots = floor.foresee_all(&[&lap[..], &lap[..]].concat()).unwrap();
    for (who, at) in &dots.people {
        for (n, step) in at.windows(2).enumerate() {
            let gone = (step[0][0] - step[1][0]).hypot(step[0][1] - step[1][1]);
            assert!(gone < ONE_FRAME, "{who}: {n} コマ目で {gone} m 飛ぶ");
        }
    }
    // どちらのチームも打ち、入るシュートも、止まるシュートもある。
    assert_eq!(dots.shots.len(), 4);
    let first = dots.shots[0].by.team;
    assert!(dots.shots.iter().any(|s| s.by.team != first));
    let goals = dots.shots.iter().filter(|s| s.result == Ending::Goal);
    assert_eq!(goals.count(), 2);
    sticks(&dots);
}

fn far(a: Point3, b: Point3) -> f64 {
    let gap: Point3 = std::array::from_fn(|i| a[i] - b[i]);
    gap[0].hypot(gap[1]).hypot(gap[2])
}

fn names(all: &Formations) -> Vec<&str> {
    all.formations.iter().map(|f| f.name.as_str()).collect()
}

/// 棒人形にする。
fn shown(dots: &Dots, at: &str) -> Play {
    let text = serde_json::to_string(dots).unwrap();
    let dots = steps::parse(&text).unwrap_or_else(|e| panic!("{at}: {e}"));
    play::parse(&dots.play().to_string()).unwrap_or_else(|e| panic!("{at}: {e}"))
}

/// 棒人形にして裁き、裁いた出来事と、出た判定も返す。
/// 走り抜ける人がゴールエリアを踏むと、得をしたかを問われる。ボールに関わっていないので、いいえと答える。
/// 味方に当たったボールをキーパーが脚で止めたのは、守る動き（5:1）。
/// つかんで止めたのは、罰則の要らない反則とする。フリースローで近い人は、自分のゴールエリアラインのすぐ外にいる（13:8）。
fn sticks(dots: &Dots) -> (Play, Vec<TimedEvent>, Vec<Value>) {
    let mut play = shown(dots, &dots.title);
    let events = play_scene::events(&play);
    loop {
        let judged = play_scene::judge_events(&play, events.clone()).unwrap();
        let outcome = serde_json::to_value(&judged.outcome).unwrap();
        if outcome["status"] == "decided" {
            let rulings = outcome["rulings"].as_array().unwrap().clone();
            return (play, judged.events, rulings);
        }
        let key = outcome["question"]["key"].as_str().unwrap();
        let answer = match key.split_once('.').unwrap().1 {
            "gains_advantage" | "attack_continues" | "clear_chance" => json!(false),
            "saving_in_goal_area" => json!(true),
            "severity" | "who_interfered" => json!("none"),
            _ => panic!("{}: {outcome}", dots.title),
        };
        play.judgments.insert(key.to_string(), answer);
    }
}

/// シュートの後、次にどうなるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum After {
    ThrowOff,
    GoalkeeperThrow,
    ThrowIn,
    /// 跳んだ守りに当たって、打った側が拾った。
    WonBack,
    /// 跳んだ守りに当たって、守っていた側が拾った。
    Lost,
}

impl After {
    fn of(shot: &steps::Shot) -> Self {
        let Ending::Touch { by, .. } = shot.result else {
            return match shot.result {
                Ending::Goal => After::ThrowOff,
                _ => After::GoalkeeperThrow,
            };
        };
        if shot.block != Some(by) {
            return After::GoalkeeperThrow;
        }
        match shot.off.as_ref().unwrap().end.map(|end| end.how) {
            Some(Stop::Goal) => After::ThrowOff,
            Some(Stop::OuterGoal | Stop::Side) => After::ThrowIn,
            Some(Stop::FarGoal | Stop::FarOuterGoal) => panic!("今ある動きと並びでは起きない"),
            Some(Stop::Save(_)) => After::GoalkeeperThrow,
            None => {
                let restart = shot.restart.as_ref().unwrap();
                if restart.by.team == shot.by.team {
                    After::WonBack
                } else if restart.by.id == Id::Player(1) {
                    After::GoalkeeperThrow
                } else {
                    After::Lost
                }
            }
        }
    }

    /// 競技が止まるなら、競技規則での再開と、投げるチーム。
    fn ruled(self, shot: &steps::Shot) -> Option<[Value; 2]> {
        let (throw, team) = match self {
            After::ThrowOff => ("throw_off", shot.by.team.other()),
            After::GoalkeeperThrow => ("goalkeeper_throw", shot.by.team.other()),
            After::ThrowIn => ("throw_in", shot.by.team),
            After::WonBack | After::Lost => return None,
        };
        Some([json!(throw), json!(team)])
    }

    /// 打った側が、続けて攻めるか。
    fn again(self) -> bool {
        matches!(self, After::ThrowIn | After::WonBack)
    }
}

/// 棒人形にして裁き、シュートと、つかんで止めた所ごとに、競技規則どおりに続いているかを見る。
fn plays_on(dots: &Dots, at: &str) -> (Play, Vec<TimedEvent>) {
    let (play, events, given) = sticks(dots);
    let shots = restarted(dots, at);
    let expected = shots
        .iter()
        .filter_map(|s| Some((s.release, After::of(s).ruled(s)?)));
    let fouls = dots.fouls.iter();
    let fouls = fouls.map(|f| (f.at, [json!("free_throw"), json!(f.on.team)]));
    let mut expected: Vec<_> = expected.chain(fouls).collect();
    expected.sort_by(|a, b| a.0.total_cmp(&b.0));
    let expected: Vec<_> = expected.into_iter().map(|e| e.1).collect();
    // 図が途中で切れたシュートの判定は、見ない。
    let given = &throws(&given)[..expected.len()];
    assert_eq!(given, expected, "{at}");
    let turned = shots.iter().filter(|s| !After::of(s).again());
    let until = shots.last().map(|s| s.restart.as_ref().unwrap().at);
    let turns = play.turns().into_iter().filter(|t| Some(*t) < until);
    assert_eq!(turns.count(), turned.count(), "{at}");
    for shot in shots {
        let (after, restart) = (After::of(shot), shot.restart.as_ref().unwrap());
        let again = restart.by.team == shot.by.team;
        assert_eq!(again, after.again(), "{at}: {shot:?}");
        assert_eq!(
            restart.whistle.is_some(),
            after == After::ThrowOff,
            "{at}: {restart:?}"
        );
        let next = dots.passes.iter().find(|p| p.release > shot.release);
        assert_eq!(next.unwrap().by, restart.by, "{at}");
    }
    (play, events)
}

/// 出た判定の、再開のスローと投げるチーム。
fn throws(given: &[Value]) -> Vec<[Value; 2]> {
    let throw = |r: &Value| ["throw", "team"].map(|key| r["restart"][key].clone());
    given.iter().map(throw).collect()
}

/// 図の長さ（秒）。何度も打った側に戻れば、終わらないので途中で切れる。
fn long(dots: &Dots) -> f64 {
    dots.people[&dots.holder].len() as f64 * dots.every
}

/// 拾った人が、並びの所へ着くまでの、長くてもこれだけの間（秒）。
const PICKED: f64 = 2.0;

/// 後が続くシュート。続かないのは、図が途中で切れたときか、拾った人が次のパスの前に並び終えて、そこで終わったときの、最後の 1 本だけ。
fn restarted<'a>(dots: &'a Dots, at: &str) -> &'a [steps::Shot] {
    let goes_on = |s: &steps::Shot| {
        s.restart.as_ref().is_some_and(|r| {
            // 得点の後は、笛が鳴ってから続く。
            dots.passes.iter().any(|p| p.release > r.at)
                && (r.whistle.is_some() || After::of(s) != After::ThrowOff)
        })
    };
    let all = dots.shots.len();
    let on = dots.shots.iter().take_while(|s| goes_on(s)).count();
    let whole = on == all && all > 0;
    let last = dots.shots.last().and_then(|s| s.restart.as_ref());
    let picked = last.is_some_and(|r| long(dots) - r.at < PICKED);
    assert!(
        whole || on + 1 >= all && (picked || long(dots) > 50.0),
        "{at}: {:.2} 秒で終わる {:?}",
        long(dots),
        dots.shots
    );
    &dots.shots[..on]
}

/// 返しの攻めまで見せるか、途中で切れる。
fn comes_back(dots: &Dots, at: &str) {
    let back = dots.shots.iter().any(|s| s.by.team != dots.attack);
    assert!(back || long(dots) > 50.0, "{at}: {:.0} 秒", long(dots));
}

/// 守りの並び・歩数ごとに、パスを回している図。歩数と、守りの並びの名前を付ける。
fn circulating() -> impl Iterator<Item = (Floor, u8, String)> {
    static ALL: LazyLock<Vec<(Floor, u8, String)>> =
        LazyLock::new(|| circulating_on(floor()).collect());
    ALL.iter().cloned()
}

fn circulating_on(mut floor: Floor) -> impl Iterator<Item = (Floor, u8, String)> {
    let (defense, ..) = read();
    let names: Vec<_> = defense.formations.iter().map(|f| f.name.clone()).collect();
    floor.foresee(&Order::Circulate).unwrap();
    names.into_iter().flat_map(move |name| {
        let mut lined = floor.clone();
        lined.foresee(&formation_of("defense", &name)).unwrap();
        (0..=3).map(move |steps| {
            let mut floor = lined.clone();
            floor.foresee(&Order::Paces { steps }).unwrap();
            (floor, steps, name.clone())
        })
    })
}

#[test]
fn circulation_becomes_sticks_and_is_legal() {
    let (_, attack, _) = read();
    for name in names(&attack) {
        for (mut floor, ..) in circulating() {
            let dots = floor.foresee(&formation_of("attack", name)).unwrap();
            assert!(
                dots.title.ends_with(&format!("対 {name}")),
                "{}",
                dots.title
            );
            assert!(dots.passes.len() > 5 && dots.shots.is_empty());
            assert_eq!(sticks(&dots).2, Vec::<Value>::new(), "{}", dots.title);
        }
    }
}

/// どの動きも、パスを順に出して、最後に受けた人か、打てずに続けた後の人が打つ。跳んだ守りに当たらなければ、キーパーの逆へ入る。
/// 入れられた側はスローオフをして、止めた側はそのまま、パスで運びながら上がり、同じ動きで返す。
/// 跳んだ守りに当たって打った側に戻るか、つかんで止められれば、同じ動きをもう一度する。どの攻めにも、違反が無い。
#[test]
fn every_move_goes_there_and_back() {
    let (.., moves) = read();
    for m in &moves {
        for (mut floor, paces, _) in circulating() {
            let aim = CORNERS[usize::from(paces)];
            floor
                .order(&order(json!({"do": "aim", "to": aim})))
                .unwrap();
            let dots = floor.foresee(&round_of(&m.name)).unwrap();
            let at = format!("{}・{paces} 歩・{aim}", dots.title);
            let (play, events) = plays_on(&dots, &at);
            comes_back(&dots, &at);
            let shots = play
                .actions
                .iter()
                .filter(|a| matches!(&a.kind, Kind::Throw(t) if t.to == Target::Goal));
            assert_eq!(shots.count(), dots.shots.len(), "{at}");
            let written: Vec<_> = m
                .steps
                .iter()
                .map(|s| s.pass.each_ref().map(number))
                .collect();
            let numbers = |passes: &[steps::Pass]| -> Vec<_> {
                let id = |who: Person| match who.id {
                    Id::Player(n) => n,
                    _ => panic!("{who}"),
                };
                passes.iter().map(|p| [id(p.by), id(p.to)]).collect()
            };
            // 打てなければ、書いたパスの後にも続く。
            let done = |from: usize, until: usize| {
                let made = numbers(&dots.passes[from..until]);
                made.windows(written.len()).any(|w| w == written)
            };
            let split = |s: &steps::Shot| dots.passes.partition_point(|p| p.release < s.release);
            let ends = dots.shots.iter().skip(1).map(split);
            let ends = ends.chain([dots.passes.len()]);
            let fouled = |by: Person, until: f64| {
                let mut fouls = dots.fouls.iter();
                fouls.any(|f| f.on.team == by.team && f.at < until)
            };
            let mut was = None;
            if let Some(foul) = dots.fouls.first()
                && !dots.shots.iter().any(|s| s.release < foul.at)
            {
                let first = dots.passes.partition_point(|p| p.release < foul.at);
                assert!(done(0, first), "{at}");
            }
            let mut last = 0;
            for (shot, end) in restarted(&dots, &at).iter().zip(ends) {
                let first = split(shot);
                // 打った側が攻め直すときは、入れ替わったままの人が、今いる所の役をする。
                if was != Some(shot.by.team) && !fouled(shot.by, shot.release) {
                    assert!(done(last, first), "{at}");
                }
                last = first;
                was = Some(shot.by.team);
                let (after, passes) = (After::of(shot), &dots.passes[first..end]);
                let restart = shot.restart.as_ref().unwrap();
                match after {
                    // 競技は止まらないので、拾った人が、持って上がり、パスを出す。
                    After::WonBack | After::Lost => {
                        assert!(passes[0].release - restart.at < 1.1, "{at}: {passes:?}");
                    }
                    // キーパーが中央へ出し、受けた人が投げる。その後は、上がりながら続けてパスを出す。
                    After::ThrowOff => {
                        let [keeper, centre, up, ..] = passes else {
                            panic!("{at}: {passes:?}");
                        };
                        assert_eq!((numbers(passes)[0][0], keeper.to), (1, centre.by), "{at}");
                        let taken = |e: &TimedEvent| matches!(e.event, Event::TakeThrow { by, fault: None } if by == centre.by);
                        assert!(events.iter().any(taken), "{at}");
                        assert!(centre.release - shot.release < 6.0, "{at}: {centre:?}");
                        assert!(up.release - centre.catch < 1.1, "{at}: {up:?}");
                    }
                    After::GoalkeeperThrow | After::ThrowIn => {}
                }
            }
        }
    }
}

/// 跳ぶシュートの、踏み切る足が着いたときに、打つ人に 2 番目に近い守りが、ゴール側の横 2 m までにいれば、跳んで手を出す。
#[test]
fn the_second_nearest_jumps_when_in_reach() {
    let (.., moves) = read();
    let mut jumped = [0; 3];
    // 1 歩で打つように書けば、足が合うのを待てずに、床から打つ人も出る。
    let (defense, attack, _) = read();
    let short = MOVES.replace(r#""carry": 3, "shoot""#, r#""carry": 1, "shoot""#);
    let short = moves::cast_all(&moves::parse(&short).unwrap(), &attack).unwrap();
    let short = Floor::new(vec![defense, attack], short).unwrap();
    for (attack, fresh) in [("3-3", floor()), ("2-4", short)] {
        let lined = circulating_on(fresh).map(|(mut floor, ..)| {
            floor.foresee(&formation_of("attack", attack)).unwrap();
            floor
        });
        let lined: Vec<_> = lined.collect();
        for (m, warm) in moves.iter().flat_map(|m| lined.iter().map(move |l| (m, l))) {
            let mut floor = warm.clone();
            let dots = floor.foresee(&move_of(&m.name)).unwrap();
            let Some(shot) = dots.shots.first() else {
                continue;
            };
            let Some(leap) = &shot.leap else {
                assert_eq!(shot.block, None, "{}", dots.title);
                jumped[0] += 1;
                continue;
            };
            let plant = ((leap.takeoff - jump::PLANT_TO_TAKEOFF) / dots.every).floor() as usize;
            let [x, y] = dots.people[&shot.by][plant];
            let line = [dots.goal[0] - x, dots.goal[1] - y];
            let long = line[0].hypot(line[1]);
            let foes = dots
                .people
                .iter()
                .filter(|(p, _)| p.team != shot.by.team && p.id != Id::Player(1));
            let mut near: Vec<_> = foes
                .map(|(who, path)| {
                    let to = [path[plant][0] - x, path[plant][1] - y];
                    let front = (to[0] * line[0] + to[1] * line[1]) / long;
                    let aside = (to[0] * line[1] - to[1] * line[0]).abs() / long;
                    (to[0].hypot(to[1]), *who, front, aside)
                })
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (_, who, front, aside) = near[1];
            // 点は 0.04 秒おきなので、境目の近くは分からない。
            if (aside - 2.0).abs() < 0.1
                || near[2].0 - near[1].0 < 0.1
                || near[1].0 - near[0].0 < 0.1
            {
                continue;
            }
            let reaches = front > 0.0 && aside < 2.0;
            assert_eq!(
                shot.block,
                reaches.then_some(who),
                "{}: {near:?}",
                dots.title
            );
            jumped[1 + usize::from(reaches)] += 1;
        }
    }
    assert!(jumped.iter().all(|n| *n > 0), "{jumped:?}");
}

/// 書いた終わり方が、棒人形でボールが体に当たったか、枠の中か外を通ったかと合う。
/// キーパーが止めたか外れた後は、笛を待たずに、キーパーが味方へ出す。跳んだ守りが止めた後は、拾った人が出す。
#[test]
fn a_shot_ends_where_the_ball_goes() {
    let (.., moves) = read();
    let mut blocked = 0;
    for formation in ["6-0", "5-1", "3-2-1"] {
        let aims = CORNERS.into_iter().chain(["wide", "lob"]);
        // 山なりのボールには、どの隅へ手を出すかは効かない。
        let guards = |aim| &CORNERS[..if aim == "lob" { 1 } else { CORNERS.len() }];
        let lined = aims.flat_map(|aim| guards(aim).iter().map(move |guard| (aim, *guard)));
        let lined = lined.map(|(aim, guard)| {
            let mut floor = facing(aim, guard);
            floor.foresee(&formation_of("defense", formation)).unwrap();
            (floor, aim, guard)
        });
        for ((warm, aim, guard), m) in lined.flat_map(|l| moves.iter().map(move |m| (l.clone(), m)))
        {
            let mut floor = warm;
            let dots = floor.foresee(&move_of(&m.name)).unwrap();
            let at = format!("{}・{aim} を {guard}", dots.title);
            // 何度もつかんで止められて、打てないまま切れることがある。
            let shot = dots.shots.first();
            let Some(shot) = shot.filter(|s| s.restart.is_some()) else {
                assert!(long(&dots) > 50.0, "{at}");
                continue;
            };
            let (play, _, given) = sticks(&dots);
            let given = &given[dots.fouls.len()..];
            let keeper = Person {
                team: shot.by.team.other(),
                id: Id::Player(1),
            };
            let motion = Motion::new(&play);
            // 跳んだ守りが止めたなら、その人までの間。
            let stopper = match shot.result {
                Ending::Touch { by, .. } => by,
                _ => keeper,
            };
            let gap = |t: f64| {
                let frame = motion.at(t);
                touch::nearest(&frame.people[&stopper], frame.ball.unwrap()).gap
            };
            let long = shot.ends - shot.release;
            let flying = (1..100).map(|n| gap(shot.release + long * f64::from(n) / 100.0));
            let nearest = flying.fold(f64::MAX, f64::min);
            let next = dots.passes.iter().find(|p| p.release > shot.release);
            let restart = shot.restart.as_ref().unwrap();
            let whistled = restart.whistle.is_some();
            let after = After::of(shot);
            // 拾ったときにもう並んでいれば、次のパスの前に終わる。
            assert!(next.is_none_or(|p| p.by == restart.by), "{at}");
            assert_eq!(whistled, after == After::ThrowOff, "{at}");
            let kept = matches!(after, After::ThrowOff | After::GoalkeeperThrow);
            assert_eq!(restart.by == keeper, kept, "{at}");
            let met = gap(shot.ends - 0.001);
            if stopper != keeper {
                assert_eq!(shot.block, Some(stopper), "{at}");
                assert!(
                    met < 0.05 && nearest > -SLIP,
                    "{at}: {met:.3} と {nearest:.3} m"
                );
                let expected: Vec<_> = after.ruled(shot).into_iter().collect();
                assert_eq!(throws(given), expected, "{at}");
                blocked += 1;
                continue;
            }
            let given = given[0].clone();
            let stopped = json!("goalkeeper_throw");
            match shot.result {
                Ending::Goal => {
                    assert!(aim != "wide" && aim != guard, "{at}");
                    assert!(nearest > -SLIP, "{at}: {nearest:.2} m");
                    assert_eq!(given["goal"], json!(shot.by.team), "{at}");
                }
                Ending::Touch { .. } => {
                    // 近くから打たれると、前へ出たキーパーは、手を出した所と違っても体に当てる。
                    // 遠くからでも、左右が合っていれば、体のすぐ脇を通る球は当たる。
                    let pivot = shot.by.id == Id::Player(number(&"PV".into()));
                    let side = |corner: &str| corner.starts_with("far");
                    assert!(pivot || aim == "lob" || side(aim) == side(guard), "{at}");
                    // ポストへ落とされた直後と、山なりのボールには、キーパーがまだ動きながら手を出すので、もっとずれる。
                    let most = if pivot || aim == "lob" { 0.10 } else { SLIP };
                    assert!(met < most && nearest > -SLIP, "{at}: {met:.2} m");
                    assert_eq!(given["restart"]["throw"], stopped, "{at}");
                }
                Ending::Out => {
                    assert_eq!(aim, "wide", "{at}");
                    assert!(nearest > 0.0, "{at}: {nearest:.2} m");
                    assert_eq!(given["restart"]["throw"], stopped, "{at}");
                }
            }
        }
    }
    assert!(blocked > 0);
}

/// キーパーは、守りの前から打つ人には下がって待ち、守りの裏で受けたポストには、打たれるまでに前へ出る。
/// 前へ出ても、同じ隅へ打たれれば止めて、ボールを拾う。マンツーマンでは、遠くへ走り込んだポストに間に合わないことがある。
#[test]
fn the_keeper_comes_out_to_a_shooter_up_close() {
    let (defense, _, moves) = read();
    let feed = order(json!({"do": "feed", "to": "PV"}));
    let (mut back, mut pivot) = (Vec::new(), Vec::new());
    for (name, corner) in names(&defense)
        .into_iter()
        .flat_map(|n| CORNERS.map(|c| (n, c)))
    {
        let mut warm = facing(corner, corner);
        warm.foresee(&formation_of("defense", name)).unwrap();
        for (m, fed) in moves.iter().flat_map(|m| [(m, false), (m, true)]) {
            let mut floor = warm.clone();
            if fed {
                floor.order(&feed).unwrap();
            }
            let dots = floor.foresee(&move_of(&m.name)).unwrap();
            let at = format!("{}・{corner}", dots.title);
            let Some(shot) = dots.shots.first().filter(|s| s.restart.is_some()) else {
                assert!(!dots.fouls.is_empty(), "{at}");
                continue;
            };
            let keeper = Person {
                team: shot.by.team.other(),
                id: Id::Player(1),
            };
            let out = |t: f64| {
                let track = &dots.people[&keeper];
                between(track[(t / dots.every) as usize], dots.goal)
            };
            let depths = [-1.5, 0.0, 0.3].map(|after| out(shot.release + after));
            if shot.by.id == Id::Player(number(&"PV".into())) {
                let stopped = matches!(shot.result, Ending::Touch { by, .. } if by == keeper);
                assert!(stopped || name == "マンツーマン", "{at}");
                let picked = shot.restart.as_ref().unwrap().at - shot.ends;
                assert!(picked > 0.3, "{at}: {picked:.2} 秒で拾う");
                pivot.push(depths);
            } else {
                back.push(depths);
            }
        }
    }
    let half = |all: &[[f64; 3]], i: usize| half(all.iter().map(|d| d[i]).collect());
    assert!(pivot.len() > 50 && back.len() > 50);
    let (early, late) = (half(&back, 0), half(&back, 1));
    assert!(
        early < 1.1 && late < 1.1,
        "バックに {early:.2} → {late:.2} m"
    );
    // 打たれた後も、止まらずに前へ進む。
    let [early, late, after] = [0, 1, 2].map(|i| half(&pivot, i));
    assert!(
        early < 1.1 && late > 1.7 && after > late + 0.3,
        "ポストに {early:.2} → {late:.2} → {after:.2} m"
    );
}

/// 山なりのボールは、前へ出たキーパーの頭の上を越えて入る。前へ出ていなければ、下がって、下りてきた所を取れる。
/// 遠くからなら、必ず取る。近くからなら、もう隅へ動いているので、立て直せたときだけ。
#[test]
fn a_lob_beats_only_a_keeper_who_came_out() {
    let (.., moves) = read();
    let feed = order(json!({"do": "feed", "to": "PV"}));
    let (mut over, mut caught, mut again) = (0, 0, 0);
    for (formation, guard) in ["6-0", "5-1", "3-2-1", "4-2", "3-3"]
        .into_iter()
        .flat_map(|f| CORNERS.map(|guard| (f, guard)))
    {
        let mut warm = facing("lob", guard);
        warm.foresee(&formation_of("defense", formation)).unwrap();
        for (m, fed) in moves.iter().flat_map(|m| [(m, false), (m, true)]) {
            if !fed && guard != CORNERS[0] {
                continue;
            }
            let mut floor = warm.clone();
            if fed {
                floor.order(&feed).unwrap();
            }
            let dots = floor.foresee(&move_of(&m.name)).unwrap();
            let at = format!("{}・キーパーは {guard}", dots.title);
            let Some(shot) = dots.shots.first().filter(|s| s.restart.is_some()) else {
                assert!(!dots.fouls.is_empty(), "{at}");
                continue;
            };
            let keeper = Person {
                team: shot.by.team.other(),
                id: Id::Player(1),
            };
            let out = |t: f64| {
                let track = &dots.people[&keeper];
                between(track[(t / dots.every) as usize], dots.goal)
            };
            let depth = out(shot.release);
            let saved = matches!(shot.result, Ending::Touch { by, .. } if by == keeper);
            let near = shot.by.id == Id::Player(number(&"PV".into()));
            assert!(near || saved, "{at}: {depth:.2} m 前");
            assert!(!saved || depth < 1.3, "{at}: {depth:.2} m 前");
            assert!(!saved || out(shot.ends) < depth, "{at}: 下がらない");
            assert_eq!(near && saved, saved && shot.again.is_some(), "{at}");
            let first = if near { Cue::Plant } else { Cue::Release };
            assert_eq!(shot.save.unwrap().sees, first, "{at}");
            // 跳んだ守りの手の上を通る。当たると、手を出していないキーパーを、ボールが素通りする。
            assert!(shot.off.is_none(), "{at}");
            match (near, saved) {
                (true, true) => again += 1,
                (true, false) => over += 1,
                _ => caught += 1,
            }
        }
    }
    assert!(
        over > 100 && caught > 50 && again > 0,
        "{over} 本が入り、{caught} 本を取り、{again} 本は立て直して取る"
    );
}

/// 止めに動くキーパーと、動き出す時刻と、手を出す所。
type Saved = (Person, f64, Point3);

/// どの動きでも、狙う所とキーパーの手を、4 つの隅でそろえたプレー。
static SAVED: LazyLock<Vec<(String, Play, Vec<Saved>)>> = LazyLock::new(|| {
    let (.., moves) = read();
    let all = moves.iter().flat_map(|m| CORNERS.map(|guard| (m, guard)));
    let all = all.map(|(m, guard)| {
        let mut floor = facing(guard, guard);
        let (play, ..) = sticks(&floor.foresee(&move_of(&m.name)).unwrap());
        let saves = play.actions.iter().filter_map(|a| match a.kind {
            Kind::Save {
                by,
                start,
                reach_point,
                ..
            } => Some((by, start, reach_point)),
            _ => None,
        });
        let saves = saves.collect();
        (format!("{}・{guard}", play.title), play, saves)
    });
    all.collect()
});

/// 打たれるキーパーは、足を開いて腰を落として待つ。ボールが遠い間は立っている。
#[test]
fn the_keeper_waits_low_on_wide_feet() {
    let (mut wide, mut stood, mut guarding) = (Vec::new(), Vec::new(), 0);
    for (at, play, saves) in SAVED.iter() {
        let motion = Motion::new(play);
        // 構えを解いても、足が宙で待たない。
        for team in [Team::White, Team::Black] {
            let feet = &play.people[&Person {
                team,
                id: Id::Player(1),
            }]
                .feet;
            for foot in [play::Side::Left, play::Side::Right] {
                let steps: Vec<_> = feet.iter().filter(|c| c.foot == foot).collect();
                for w in steps.windows(2) {
                    let air = w[1].down - w[0].up;
                    assert!(
                        air < 0.7,
                        "{at}: {:.1} 秒から {air:.2} 秒、宙にある",
                        w[0].up
                    );
                }
            }
        }
        for &(by, start, _) in saves {
            let j = motion.at(start).people[&by].clone();
            let hips = j.hips[2];
            assert!((0.70..0.79).contains(&hips), "{at}: 腰が {hips:.2} m");
            wide.push(far(j.ankle[0], j.ankle[1]));
            // 攻守が入れ替われば、逆のゴールのキーパーが、遠くから手を上げて守る。
            let foe = Person {
                team: by.team.other(),
                ..by
            };
            for n in (start / 0.5) as u32..(play.duration / 0.5) as u32 {
                let frame = motion.at(f64::from(n) * 0.5);
                let (j, ball) = (&frame.people[&foe], frame.ball.unwrap());
                if between([j.hips[0], j.hips[1]], [ball[0], ball[1]]) > 14.0 {
                    let (hips, hand) = (j.hips[2], j.hand[0][2]);
                    stood.push(hips);
                    guarding += usize::from(hand > hips);
                }
            }
        }
    }
    let saves = wide.len();
    let (wide, stood) = (half(wide), half(stood));
    assert!((0.75..1.05).contains(&wide), "足首の間が {wide:.2} m");
    assert!(stood > 0.88, "遠いのに腰が {stood:.2} m");
    assert!(guarding > saves, "{guarding} 枚");
}

/// キーパーは、高い球を立ったまま両手を上げて止め、低い球は、球の側の脚を伸ばして滑り込み、腰を落として止める。
#[test]
fn the_keeper_stands_for_high_balls_and_slides_for_low_ones() {
    for (at, play, saves) in SAVED.iter() {
        let motion = Motion::new(play);
        for &(by, start, reach_point) in saves {
            let form = Form::of(reach_point);
            let reach = start + saving::REACH;
            let body = |after: f64| motion.at(reach + after).people[&by].clone();
            let knee = |j: &Joints, i: usize| {
                let bones = far(j.hip[i], j.knee[i]) + far(j.knee[i], j.ankle[i]);
                far(j.hip[i], j.ankle[i]) / bones
            };
            let feet = &play.people[&by].feet;
            let on_floor = |t: f64| feet.iter().any(|c| c.down <= t && t < c.up);
            assert!(
                (0..100).all(|n| on_floor(start + form.settled() * f64::from(n) / 100.0)),
                "{at}"
            );
            if at.ends_with("high") {
                let up = body(0.0);
                assert!(up.hand.iter().all(|h| h[2] > up.shoulder[0][2]), "{at}");
                let mut frames = (0..=45).map(|n| body(f64::from(n) / 100.0));
                assert!(frames.all(|j| j.hips[2] > 0.65), "{at}");
            } else {
                let sat = body(form.hold - saving::REACH);
                assert!(sat.hips[2] < 0.45, "{at}: 腰が {:.2} m", sat.hips[2]);
                let legs = [0, 1].map(|i| knee(&sat, i));
                let [bent, long] = [legs[0].min(legs[1]), legs[0].max(legs[1])];
                // 前へ動きながら滑り込むと、足が着いた後も腰が寄るので、伸ばした膝も少し曲がる。120 度まで。
                let straight = 60_f64.to_radians().sin();
                assert!(long > straight && bent < 0.8, "{at}: 脚の伸び {legs:.2?}");
                let stretched = usize::from(legs[1] > legs[0]);
                assert!(
                    sat.toe[stretched][2] > sat.heel[stretched][2] + 0.05,
                    "{at}"
                );
            }
        }
    }
}

/// 前の守りに当たったボールは、跳ね返った先で、先に届いた人が拾う。誰も届かずに線を越えれば、打った側のスローインになる。
/// 打った側に戻れば、攻守は入れ替わらず、同じゴールへもう一度打つ。
#[test]
fn a_blocked_ball_goes_where_it_bounces() {
    let (.., moves) = read();
    let mut found: BTreeMap<After, usize> = BTreeMap::new();
    let mut running = 0;
    for (mut floor, m, how) in blockable(&moves) {
        let dots = floor.foresee(&round_of(&m.name)).unwrap();
        if dots.shots.iter().all(|s| s.off.is_none()) {
            continue;
        }
        let at = format!("{}・{how}", dots.title);
        plays_on(&dots, &at);
        comes_back(&dots, &at);
        let shots = restarted(&dots, &at).iter();
        for shot in shots.filter(|s| s.off.is_some()) {
            let after = After::of(shot);
            *found.entry(after).or_default() += 1;
            if matches!(after, After::WonBack | After::Lost) {
                let speed = carried_inside(&dots, shot.restart.as_ref().unwrap(), &at);
                running += usize::from(speed > 1.0);
            }
        }
        for pair in dots.shots.windows(2) {
            let (shot, next) = (&pair[0], &pair[1]);
            let again = After::of(shot).again();
            assert_eq!(again, next.by.team == shot.by.team, "{at}");
            assert_eq!(again, next.aim[0] == shot.aim[0], "{at}");
        }
    }
    for after in [After::WonBack, After::Lost, After::ThrowIn] {
        assert!(found.get(&after).is_some_and(|n| *n > 1), "{found:?}");
    }
    assert!(running > 0, "走りながら拾う場面が無い");
}

/// 拾ったコートプレーヤーは、次のパスを放すまで、コートの線もゴールエリアも越えない。拾ったときの速さ（m/秒）を返す。
fn carried_inside(dots: &Dots, picked: &steps::Restart, at: &str) -> f64 {
    let path = &dots.people[&picked.by];
    let n = (picked.at / dots.every) as usize;
    let next = dots.passes.iter().find(|p| p.release > picked.at).unwrap();
    if picked.by.id != Id::Player(1) {
        for p in &path[n..=(next.release / dots.every) as usize] {
            let [x, y] = *p;
            let goal = from_goal(*p, [if x < 20.0 { 0.0 } else { 40.0 }, 10.0]);
            let inside = (0.0..=40.0).contains(&x) && (0.0..=20.0).contains(&y);
            assert!(inside && goal > 6.0, "{at}: {} {p:?}", picked.by);
        }
    }
    between(path[n - 1], path[n]) / dots.every
}

/// スローインは、線を越えた所か角で、片足をサイドラインに着けて投げる。そのとき、相手は 3 m 離れている。
/// 離れるために、ゴールエリアへ入らない。
#[test]
fn a_throw_in_is_taken_from_the_line() {
    let mut taken = [0; 2];
    for (dots, at) in &*THROWN_IN {
        let shot = &dots.shots[0];
        let end = shot.off.as_ref().unwrap().end.unwrap();
        let throw = dots.passes.iter().find(|p| p.release > shot.release);
        let throw = throw.unwrap();
        let n = (throw.release / dots.every) as usize;
        let [x, y] = dots.people[&throw.by][n];
        assert!(!(0.0..=20.0).contains(&y), "{at}: {y}");
        let side = end.how == Stop::Side;
        let from = if side { end.point[0] } else { dots.goal[0] };
        assert!((x - from).abs() < 0.3, "{at}: {x} と {from}");
        assert_eq!(y > 10.0, end.point[1] > 10.0, "{at}");
        for (who, path) in dots.people.iter().filter(|(p, _)| p.team != throw.by.team) {
            assert!(between(path[n], [x, y]) > 3.5, "{at}: {who}");
            if who.id == Id::Player(1) {
                continue;
            }
            let out = |p: [f64; 2]| from_goal(p, dots.goal);
            let given = &path[(end.at / dots.every) as usize..=n];
            let least = out(given[0]).min(6.4) - 0.01;
            assert!(given.iter().all(|p| out(*p) > least), "{at}: {who}");
        }
        taken[usize::from(side)] += 1;
    }
    assert!(taken.iter().all(|n| *n > 0), "{taken:?}");
}

/// スローインを放すのが、両足が宙にある瞬間に当たっても、放すのを早めた先で、足が線の上にある。
#[test]
fn a_throw_in_from_a_step_still_has_a_foot_on_the_line() {
    let mut early = 0;
    for (dots, title) in &*THROWN_IN {
        let shot = &dots.shots[0];
        let n = dots.passes.iter().position(|p| p.release > shot.release);
        let n = n.unwrap();
        for late in (0..8).map(|k| f64::from(k) * 0.02) {
            let mut dots = dots.clone();
            let throw = &mut dots.passes[n];
            throw.release += late;
            let (by, asked) = (throw.by, throw.release);
            if asked + 0.1 > throw.catch {
                break;
            }
            let play = play::parse(&dots.play().to_string()).unwrap();
            let throws = play.actions.iter().filter_map(|a| match &a.kind {
                Kind::Throw(t) if t.by == by && t.release > shot.release + 0.01 => Some(t.release),
                _ => None,
            });
            let at = throws.min_by(f64::total_cmp).unwrap();
            early += usize::from(at < asked - 0.005);
            let feet = play.people[&by].feet.iter();
            let mut down = feet.filter(|c| c.down <= at && at < c.up);
            let on_line = down.any(|c| Point(c.toe[0], c.toe[1]).on_side_line());
            assert!(on_line, "{title}・{late:.2} 秒遅らせる");
        }
    }
    assert!(early > 0, "宙にある瞬間に当たらない");
}

/// 拾う・受ける手がボールに届き、走り出しや拾う間にも、体がちぎれない。
#[test]
fn bodies_hold_together_there_and_back() {
    let (.., moves) = read();
    let ends = [
        ("6-0", "far_low", "near_high"),
        ("6-0", "far_low", "far_low"),
        ("6-0", "near_high", "near_high"),
        ("6-0", "wide", "near_low"),
        ("6-0", "near_low", "near_high"),
        // 離れていくボールを、走りながら拾う。
        ("4-2", "near_low", "far_low"),
        // 打つ人が、つかんで止められる。
        ("マンツーマン", "far_low", "near_high"),
    ];
    for (m, (name, aim, guard)) in moves.iter().flat_map(|m| ends.map(|end| (m, end))) {
        let mut floor = facing(aim, guard);
        if name != "6-0" {
            floor.foresee(&formation_of("defense", name)).unwrap();
        }
        let (play, ..) = sticks(&floor.foresee(&round_of(&m.name)).unwrap());
        let motion = Motion::new(&play);
        for a in &play.actions {
            if let Kind::Catch { by, at, point } = &a.kind {
                let gaps = motion.at(*at).people[by].hand.map(|h| far(h, *point));
                let near = gaps[0].min(gaps[1]);
                assert!(near < 0.05, "{}・{aim}・{}: {near:.2} m", m.name, a.id);
            }
        }
        let mut was = motion.at(0.0);
        for n in 1..=(play.duration * 100.0) as u32 {
            let now = motion.at(f64::from(n) / 100.0);
            let whistles = now.referees.iter().zip(&was.referees);
            let whistles = whistles.map(|(j, old)| ("審判".to_string(), j, old));
            let people = now.people.iter();
            let people = people.map(|(who, j)| (who.to_string(), j, &was.people[who]));
            for (who, j, old) in people.chain(whistles) {
                let head = far(old.head, j.head) * 100.0;
                let foot = [0, 1].map(|i| far(old.ankle[i], j.ankle[i]) * 100.0);
                let hand = [0, 1].map(|i| far(old.hand[i], j.hand[i]) * 100.0);
                let throws = play.actions.iter().any(|a| {
                    matches!(&a.kind, Kind::Throw(s)
                        if s.draw < now.at && now.at < s.release + 0.1 && s.by.to_string() == who)
                });
                assert!(
                    // 預けて走り出す人は、0.4 秒で 7 m/秒になる（squad.rs の DASH）。
                    // 投げ終えて下がり始める人は、足を寄せるときに頭が 0.05 秒で 0.4 m 動くことがある。
                    // 走り込んで受けてすぐ出す人は、後ろに残した足が床を離れる 1 コマだけ、足が 22 m/秒になる。
                    // 投げる手は、投げる間だけ速い。
                    head < 12.0
                        && foot[0].max(foot[1]) < 23.0
                        && (throws || hand[0].max(hand[1]) < 25.0),
                    "{}・{aim} を {guard}・{who}・{:.2} 秒: 頭 {head:.0}・足 {foot:.0?}・手 {hand:.0?} m/秒",
                    m.name,
                    now.at
                );
            }
            was = now;
        }
    }
}

/// 待つ人と審判は手を下ろし、受ける前には上げている。守る人は、ボールが近いと手を広げる。
#[test]
fn hands_come_up_only_when_needed_soon() {
    let mut floor = floor();
    // ボールの近くまで出る守り。
    floor.foresee(&formation_of("defense", "3-2-1")).unwrap();
    let (play, ..) = sticks(&floor.foresee(&Order::Circulate).unwrap());
    let motion = Motion::new(&play);
    let attack = play.state.possession().unwrap();
    // 受ける 1.3 秒前から、投げて 1 秒後まで。最後に受けた人は、持ったまま。
    let busy = |who: Person, t: f64| {
        play.actions.iter().any(|a| match &a.kind {
            Kind::Catch { by, at, .. } => *by == who && at - 1.3 < t && t < at + 2.0,
            Kind::Throw(s) => s.by == who && s.draw - 2.0 < t && t < s.release + 1.0,
            _ => false,
        })
    };
    // 肩から手までの下がり（腕を伸ばした長さに対する比）。
    let low = |j: &Joints| [0, 1].map(|i| (j.shoulder[i][2] - j.hand[i][2]) / (0.402 * 1.85));
    let (mut waited, mut spread) = (0, [vec![], vec![]]);
    for n in 0..(play.duration * 10.0) as u32 {
        let t = f64::from(n) / 10.0;
        let (now, next) = (motion.at(t), motion.at(t + 0.1));
        let still = |a: &Joints, b: &Joints| far(a.hips, b.hips) < 0.05;
        for (j, next) in now.referees.iter().zip(&next.referees) {
            assert!(
                !still(j, next) || low(j).iter().all(|l| *l > 0.7),
                "審判 {t}"
            );
        }
        let ball = now.ball.unwrap();
        for (who, j) in &now.people {
            if who.id == Id::Player(1) || !still(j, &next.people[who]) {
                continue;
            }
            if who.team != attack {
                let away = (j.hips[0] - ball[0]).hypot(j.hips[1] - ball[1]);
                if !(4.0..7.0).contains(&away) {
                    spread[usize::from(away < 4.0)].push(far(j.hand[0], j.hand[1]));
                }
            } else if !busy(*who, t) {
                assert!(low(j).iter().all(|l| *l > 0.7), "{who} {t}: {:?}", low(j));
                waited += 1;
            }
        }
    }
    assert!(waited > 100, "{waited}");
    let [away, near] = spread.map(|all| all.iter().sum::<f64>() / all.len() as f64);
    assert!(near > away + 0.1, "近い {near:.2} m・遠い {away:.2} m");
    for a in &play.actions {
        if let Kind::Catch { by, at, .. } = &a.kind
            && *at > 1.0
        {
            let low = low(&motion.at(at - 0.3).people[by]);
            assert!(low.iter().all(|l| *l < 0.2), "{by} {at}: {low:?}");
        }
    }
}

/// 得点のたびに、攻めの名前と守りの名前が入れ替わる。続けて次の動きを見ても、そのとき攻める方が攻めの名前。
#[test]
fn names_follow_the_ends() {
    let mut floor = floor();
    let mut called = |order: &Order| {
        let (play, ..) = sticks(&floor.foresee(order).unwrap());
        ["white:4", "black:4", "white:1"].map(|who| {
            let body = &play.people[&who.parse::<Person>().unwrap()];
            [&body.name, &body.turned_name].map(|name| name.clone().unwrap())
        })
    };
    let there = [["CB", "L3"], ["L3", "CB"], ["GK", "GK"]];
    let back = there.map(|[name, turned]| [turned, name]);
    assert_eq!(called(&round_of("すぐ打つ（センター）")), there);
    assert_eq!(called(&move_of("すぐ打つ（センター）")), there);
    assert_eq!(called(&move_of("すぐ打つ（センター）")), back);
}

/// 図を続けて見ても、シュートの後に攻守が入れ替わり、キーパーは守るゴールの前に、もう 1 人は前に出て立つ。
/// 受けた人が上がる間に見返しても、得点の所から見られる。
#[test]
fn a_goal_changes_ends_on_the_floor() {
    let mut floor = floor();
    let keepers = |floor: &mut Floor| {
        let view = floor.view();
        [view.defense.keeper, view.attack.unwrap().keeper]
    };
    let near = |a: [f64; 2], b: [f64; 2]| assert!(between(a, b) < 0.2, "{a:?} と {b:?}");
    floor.foresee(&Order::Circulate).unwrap();
    assert!(between(keepers(&mut floor)[0], [0.7, 10.0]) < 1.5);
    near(keepers(&mut floor)[1], [30.6, 10.0]);
    floor.order(&move_of("すぐ打つ（センター）")).unwrap();
    while floor.view().goal == [0.0, 10.0] {
        floor.step(TICK);
    }
    // スローオフまでは、ほかの人へは出せず、打たずに入れ替えることもできない。
    floor
        .order(&order(json!({"do": "pass", "to": "LW"})))
        .unwrap();
    floor.order(&Order::Swap).unwrap();
    assert_eq!(floor.view().goal, [40.0, 10.0]);
    for _ in 0..(10.0 / TICK) as u32 {
        floor.step(TICK);
    }
    let recent = floor.recent().unwrap();
    assert_eq!(recent.shots.len(), 1);
    assert!(recent.shots[0].restart.is_some());
    sticks(&recent);
    for _ in 0..(10.0 / TICK) as u32 {
        floor.step(TICK);
    }
    assert!(between(keepers(&mut floor)[0], [39.3, 10.0]) < 1.5);
    near(keepers(&mut floor)[1], [9.4, 10.0]);
    // 反対のゴールへも、打って、入れられた側がスローオフをする。
    let dots = floor.foresee(&move_of("すぐ打つ（センター）")).unwrap();
    assert_eq!(dots.goal, [0.0, 10.0]);
    assert_eq!(sticks(&dots).2.len(), 1);
    assert_eq!(floor.view().goal, [0.0, 10.0]);
}

/// 最後に受けた人は、打つこともあれば、味方へ出して続けることもある。続けても、いつかは打つか、つかまれて終わる。
#[test]
fn an_attack_goes_on_until_a_shot_or_a_foul() {
    let (defense, _, moves) = read();
    let [mut at_once, mut later] = [0; 2];
    for (name, m) in names(&defense)
        .iter()
        .flat_map(|d| moves.iter().map(move |m| (*d, m)))
    {
        let mut floor = floor();
        floor.foresee(&formation_of("defense", name)).unwrap();
        floor.foresee(&Order::Circulate).unwrap();
        let dots = floor.foresee(&move_of(&m.name)).unwrap();
        let shot = dots.shots.first().map(|s| s.release);
        let ends = shot
            .into_iter()
            .chain(dots.fouls.first().map(|f| f.at))
            .fold(f64::MAX, f64::min);
        assert!(ends < 40.0, "{}: {ends:.0} 秒", dots.title);
        let last = &m.steps.last().unwrap().pass;
        let [by, to] = last.each_ref().map(|name| Id::Player(number(name)));
        let made = dots.passes.iter().take_while(|p| p.release < ends);
        let done = made.map(|p| (p.by.id, p.to.id)).collect::<Vec<_>>();
        if done.last() == Some(&(by, to)) {
            at_once += 1;
        } else {
            assert!(done.contains(&(by, to)), "{}", dots.title);
            later += 1;
        }
    }
    assert!(at_once > 5 && later > 5, "すぐ {at_once}・続けて {later}");
}

/// 攻守が入れ替わっても、すれ違うたびに 1 回だけ相手を交換する。打てずに攻め直せば、もう一度すれ違う。マンツーマンと、受け渡しを切ったときは替わらない。
#[test]
fn a_yugo_hands_over_once() {
    let (defense, _, moves) = read();
    let yugos: Vec<_> = moves
        .iter()
        .filter(|m| m.name.starts_with("ユーゴ"))
        .collect();
    assert_eq!(yugos.len(), 4);
    for name in names(&defense) {
        for exchange in [true, false] {
            for (first, second) in yugos.iter().flat_map(|a| yugos.iter().map(move |b| (a, b))) {
                let mut floor = floor();
                floor.foresee(&formation_of("defense", name)).unwrap();
                if !exchange {
                    floor.order(&Order::Exchange).unwrap();
                }
                for m in [first, second] {
                    let Some(changed) = hand_overs(&mut floor, &m.name) else {
                        break;
                    };
                    let at = format!("{name}・{}: {changed:?}", m.name);
                    let expected = exchange && name != "マンツーマン";
                    assert_eq!(!changed.is_empty(), expected, "{at}");
                    // 攻め直すには、下がって並び直す分だけかかる。
                    let again = changed.windows(2).all(|c| c[1].0 - c[0].0 > 3.0);
                    assert!(again, "{at}");
                    // 替わるのは、すれ違った 2 人を見ていた 2 人だけ。
                    assert!(changed.iter().all(|(_, by)| by.len() == 2), "{at}");
                }
            }
        }
    }
}

/// パスを回している所から得点までに、見る相手が替わった時刻と、替わった人。つかんで止められたら無い。
fn hand_overs(floor: &mut Floor, name: &str) -> Option<Vec<(f64, Vec<String>)>> {
    let watching = |floor: &mut Floor| -> BTreeMap<String, String> {
        let pair = |w: &Watching| (w.by.to_string(), w.whom.to_string());
        floor.view().watching.iter().map(pair).collect()
    };
    // 得点の後は、反対のゴールの前に着いてから始まる。
    floor.foresee(&Order::Circulate).unwrap();
    let mut was = watching(floor);
    let mut changed = vec![];
    floor.order(&move_of(name)).unwrap();
    let goal = floor.view().goal;
    // 打った側が拾い直せば、ゴールは替わらない。
    for n in 1..=(15.0 / TICK) as usize {
        floor.step(TICK);
        if floor.view().goal != goal {
            break;
        }
        if n % 60 == 0 && !floor.recent().unwrap().fouls.is_empty() {
            return None;
        }
        let now = watching(floor);
        if now != was {
            let by = now.iter().filter(|(by, whom)| was[*by] != **whom);
            let by = by.map(|(by, _)| by.clone()).collect();
            changed.push((n as f64 * TICK, by));
        }
        was = now;
    }
    Some(changed)
}

/// 守る人は、ボールを持つ人の体の中へ入らない。
#[test]
fn defenders_stay_out_of_the_holder() {
    let (.., moves) = read();
    for m in &moves {
        for (mut floor, ..) in circulating() {
            let dots = floor.foresee(&move_of(&m.name)).unwrap();
            let Some(shot) = dots.shots.first() else {
                continue;
            };
            let shooter = &dots.people[&shot.by];
            let last = dots.passes.iter().rfind(|p| p.release < shot.release);
            let since = (last.unwrap().catch / dots.every).ceil() as usize;
            let until = (shot.ends / dots.every) as usize;
            for (who, path) in dots.people.iter().filter(|(p, _)| p.team != shot.by.team) {
                // 受けてから、入るまで。飛んでいる間は、まだ持っていない。
                for (a, b) in path.iter().zip(shooter).take(until).skip(since) {
                    let near = (a[0] - b[0]).hypot(a[1] - b[1]);
                    assert!(near > 0.39, "{}: {who} が {near:.2} m", dots.title);
                }
            }
        }
    }
}

/// サイドが打つ動きでも、守りを離すために下がって、コートの外へ出ない。
#[test]
fn a_marked_wing_stays_on_the_court() {
    let (defense, attack, _) = read();
    let mut data: Value = serde_json::from_str(MOVES).unwrap();
    let wings = [("LW", "LB"), ("RW", "RB")];
    data["moves"][1]["casts"] = wings
        .map(|(wing, back)| json!({"name": wing, "who": {"出す": back, "打つ": wing}}))
        .into();
    let moves = moves::cast_all(&moves::parse(&data.to_string()).unwrap(), &attack).unwrap();
    let mut warm = Floor::new(vec![defense, attack], moves).unwrap();
    warm.foresee(&Order::Circulate).unwrap();
    warm.foresee(&formation_of("defense", "マンツーマン"))
        .unwrap();
    for (wing, _) in wings {
        let name = format!("すぐ打つ（{wing}）");
        let dots = warm.clone().foresee(&move_of(&name)).unwrap();
        let who = Person {
            team: dots.attack,
            id: Id::Player(number(&wing.to_string())),
        };
        let inside = |p: &[f64; 2]| (0.3..19.7).contains(&p[1]);
        assert!(dots.people[&who].iter().all(inside), "{name}");
    }
}

/// 直前の動きは、跳んで打った人がまだ着地していないうちや、誰かがボールを拾った直後や、つかまれて笛が鳴った時に見ても、棒人形にできる。
#[test]
fn the_latest_can_be_shown_at_any_moment() {
    let (mut shots, mut fouls) = (0, 0);
    // 放してすぐに守りの手に当たるシュート・キーパーが拾うシュート・つかまれる攻め。
    for (mut floor, guards, name, steps) in [
        (floor(), "6-0", "ユーゴ（右バックに預ける）", 1),
        (floor(), "6-0", "すぐ打つ（右バック）", 2),
        (close(), "3-2-1", "すぐ打つ（センター）", 1),
    ] {
        floor.foresee(&formation_of("defense", guards)).unwrap();
        floor.order(&Order::Paces { steps }).unwrap();
        floor.order(&move_of(name)).unwrap();
        for _ in 0..(18.0 / TICK) as u32 {
            floor.step(TICK);
            let dots = floor.recent().unwrap();
            steps::parse(&serde_json::to_string(&dots).unwrap()).unwrap();
            shots += dots.shots.len();
            fouls += dots.fouls.len();
        }
    }
    assert!(shots > 0 && fouls > 0, "シュート {shots}・反則 {fouls}");
}

/// 動きを始めて、シュートを放す 1 秒前から `later` 秒経った図。
fn near_shot(floor: &Floor, name: &str, later: f64) -> Floor {
    let mut floor = floor.clone();
    let dots = floor.clone().foresee_all(&[move_of(name)]).unwrap();
    floor.order(&move_of(name)).unwrap();
    let long = dots.shots[0].release - 1.0 + later;
    for _ in 0..(long / TICK) as u32 {
        floor.step(TICK);
    }
    floor
}

/// 直前の 12 秒の始まりが、打つ前後のどこに当たっても、棒人形にできる。
#[test]
fn the_latest_can_start_right_before_a_shot() {
    let (defense, _, moves) = read();
    let warm = passing();
    for name in names(&defense) {
        let mut warm = warm.clone();
        warm.foresee(&formation_of("defense", name)).unwrap();
        for m in &moves {
            let at = format!("{name}・{}", m.name);
            let mut floor = near_shot(&warm, &m.name, 12.0);
            let mut soonest = f64::MAX;
            for _ in 0..(1.1 / TICK) as u32 {
                floor.step(TICK);
                let dots = floor.recent().unwrap();
                shown(&dots, &at);
                let first = dots.shots.first().map_or(f64::MAX, |s| s.release);
                soonest = soonest.min(first);
            }
            // 腕を引き始めた後から始まるところを、確かに通った。
            assert!(soonest < 0.45, "{at}: {soonest:.2} 秒");
        }
    }
}

/// 打つ直前に別の動きを選んでも、棒人形にできる。
#[test]
fn another_move_can_be_chosen_right_before_a_shot() {
    let warm = passing();
    for name in ["すぐ打つ（センター）", "ユーゴ（右サイドに預ける）"] {
        let mut floor = near_shot(&warm, name, 0.0);
        for _ in 0..(1.1 / TICK) as u32 {
            floor.step(TICK);
            shown(&floor.clone().foresee(&Order::Circulate).unwrap(), name);
        }
    }
}

/// 守りを離し始めたら、次の動きを選んでも、打ってから始まる。
#[test]
fn a_move_chosen_while_shaking_waits_for_the_shot() {
    let mut floor = passing();
    floor
        .foresee(&formation_of("defense", "マンツーマン"))
        .unwrap();
    // 歩数があると、放した後に歩いて戻る。
    floor.foresee(&Order::Paces { steps: 0 }).unwrap();
    floor.order(&move_of("すぐ打つ（左バック）")).unwrap();
    let by = Person {
        team: floor.recent().unwrap().attack,
        id: Id::Player(3),
    };
    let far = |floor: &Floor| {
        let dots = floor.recent().unwrap();
        from_goal(*dots.people[&by].last().unwrap(), dots.goal)
    };
    let start = far(&floor);
    while far(&floor) < start + 0.3 {
        floor.step(TICK);
    }
    assert!(floor.recent().unwrap().shots.is_empty());
    floor.order(&move_of("すぐ打つ（右バック）")).unwrap();
    // 直前の動きに出るのは、入ったボールをキーパーが拾ってから。
    for _ in 0..(5.0 / TICK) as u32 {
        floor.step(TICK);
    }
    let shots = floor.recent().unwrap().shots;
    assert!(shots.len() == 1 && shots[0].by == by, "{shots:?}");
}

/// 打つ人の踏み切る足が着く前に、守りの手が届けば、つかんで止める。足が先に着けば、打てる。
/// 6m ラインの前で受けたポストは、背中でふさいだ守りにはつかまれない。
/// 止めた後は、つかまれた人が味方へ渡し、その人がフリースローを投げる。そのとき、味方は 9 m ラインの外、
/// 相手は 3 m 離れるか、自分のゴールエリアラインのすぐ外にいる。
#[test]
fn a_hand_before_the_plant_stops_the_shooter() {
    let (defense, _, moves) = read();
    let (mut stopped, mut shot) = (0, 0);
    let names = names(&defense);
    let warm = [floor(), close()].into_iter().flat_map(|mut floor| {
        floor.foresee(&Order::Circulate).unwrap();
        names.iter().map(move |name| {
            let mut warm = floor.clone();
            warm.foresee(&formation_of("defense", name)).unwrap();
            warm
        })
    });
    let every = warm.flat_map(|warm| moves.iter().map(move |m| (warm.clone(), m)));
    for (mut floor, m) in every {
        let dots = floor.foresee(&move_of(&m.name)).unwrap();
        let at = &dots.title;
        let n = |t: f64| (t / dots.every) as usize;
        let near = |on: Person, t: f64| {
            let at = dots.people[&on][n(t)];
            let ahead = |p: [f64; 2]| {
                let gap = |i: usize| (dots.goal[i] - at[i]) * (p[i] - at[i]);
                on.id != Id::Player(number(&"PV".into())) || gap(0) + gap(1) > 0.0
            };
            let foes = foes(&dots, on).map(|path| path[n(t)]);
            let gaps = foes.filter(|p| ahead(*p)).map(|p| between(p, at));
            gaps.fold(f64::MAX, f64::min)
        };
        let caught = |until: f64| dots.passes.iter().rfind(|p| p.catch < until).unwrap().catch;
        for s in &dots.shots {
            let plant = s.leap.map_or(s.release - steps::FRONT_FOOT, |leap| {
                leap.takeoff - jump::PLANT_TO_TAKEOFF
            });
            let mut t = caught(s.release) + dots.every;
            while t < plant - dots.every {
                assert!(near(s.by, t) > 0.89, "{at}: {t:.2} 秒");
                t += dots.every;
            }
            shot += 1;
        }
        if dots.fouls.is_empty() {
            continue;
        }
        let (_, events, _) = sticks(&dots);
        for f in &dots.fouls {
            let since = f.grab - caught(f.grab + 0.02);
            // 持って進めるのは 3 歩までなので、その前に打つか、つかまれる。
            assert!(since < 1.0, "{at}: {since:.2} 秒・{f:?}");
            // 点は 0.04 秒おきなので、つかんだ後の点で見る。
            let gap = near(f.on, f.grab + dots.every);
            assert!(gap < 0.9, "{at}: {gap:.2} m・{f:?}");
            stopped += 1;
            let mut after = dots.passes.iter().filter(|p| p.release > f.at);
            let (Some(toss), Some(throw)) = (after.next(), after.next()) else {
                assert!(long(&dots) > 50.0, "{at}");
                continue;
            };
            assert_eq!((toss.by, toss.to), (f.on, throw.by), "{at}");
            let taken = |e: &TimedEvent| {
                (e.at - throw.release).abs() < 0.2
                    && matches!(e.event, Event::TakeThrow { by, fault: None } if by == throw.by)
            };
            assert!(events.iter().any(taken), "{at}: {throw:?}");
            let now = n(throw.release);
            let spot = dots.people[&throw.by][now];
            for (who, path) in dots.people.iter().filter(|(p, _)| p.id != Id::Player(1)) {
                let far = from_goal(path[now], dots.goal);
                if who.team == throw.by.team {
                    assert!(far > 9.2, "{at}: {who} が {far:.2} m");
                } else {
                    let clear = between(path[now], spot) > 3.2 || far < 6.7;
                    assert!(clear && far > 6.3, "{at}: {who} が {far:.2} m");
                }
            }
        }
    }
    assert!(stopped > 5 && shot > 5, "{stopped} と {shot}");
}

/// 守りに 1 m でつかれていても、ボールが来る前に、ゴールから離れて守りを誘い出し、切り返して抜いてから受けるので、打てる。
#[test]
fn a_marked_shooter_shakes_off_the_marker() {
    let (.., moves) = read();
    let mut shots = 0;
    for m in moves.iter().filter(|m| m.steps.len() == 1) {
        let mut floor = passing();
        floor
            .foresee(&formation_of("defense", "マンツーマン"))
            .unwrap();
        let dots = floor.foresee(&move_of(&m.name)).unwrap();
        let (at, shot) = (&dots.title, &dots.shots[0]);
        assert!(dots.fouls.iter().all(|f| f.at > shot.release), "{at}");
        let n = |t: f64| (t / dots.every) as usize;
        let last = dots.passes.iter().rposition(|p| p.catch < shot.release);
        let last = last.unwrap();
        // 図は、出す人が受けた所から始まる。
        let given = last.checked_sub(1).map_or(0.0, |n| dots.passes[n].catch);
        let caught = dots.passes[last].catch;
        let shooter = &dots.people[&shot.by];
        let foes: Vec<_> = foes(&dots, shot.by).collect();
        let gap = |path: &[[f64; 2]], t: f64| between(path[n(t)], shooter[n(t)]);
        let marker = foes
            .iter()
            .min_by(|a, b| gap(a, given).total_cmp(&gap(b, given)));
        let marker = marker.unwrap();
        assert!(gap(marker, given) < 1.1, "{at}");
        // 守りも、つられて前へ出る。
        for (path, least) in [(shooter, 0.5), (*marker, 0.3)] {
            let far = |p: [f64; 2]| from_goal(p, dots.goal);
            let most = path[n(given)..n(caught)].iter().map(|p| far(*p));
            let drawn = most.fold(0.0, f64::max) - far(path[n(given)]);
            assert!(drawn > least, "{at}: {drawn:.2} m");
        }
        for path in &foes {
            assert!(gap(path, caught) > 1.5, "{at}: {:.2} m", gap(path, caught));
        }
        let ahead =
            from_goal(marker[n(caught)], dots.goal) - from_goal(shooter[n(caught)], dots.goal);
        assert!(ahead > 0.0, "{at}: 守りがまだ {ahead:.2} m 前にいる");
        assert!(caught - given < 3.5, "{at}: {:.2} 秒", caught - given);
        shots += 1;
    }
    // 道をふさぐ人は寄らないので、「スクリーン」も「すぐ打つ」と同じになる。
    assert_eq!(shots, 8);
}

/// ポストは、打つ人が受けるまでに、打つ人を見る守りの横に着き、放すまで横にいて、当たっている守りへは寄らない（8:1）。
/// 打つ人は、ふさがれた守りから見て、ふさぐ人の向こう側から打つ。ふさぐ人がいないときより、守りから離れて打てる。
#[test]
fn a_pivot_stands_in_the_markers_way() {
    let (defense, ..) = read();
    let walls = names(&defense).into_iter().filter(|w| *w != "マンツーマン");
    let casts = ["左バック", "センター", "右からセンター", "右バック"];
    let mut free = [vec![], vec![]];
    for (wall, cast) in walls.flat_map(|w| casts.map(|c| (w, c))) {
        let [dots, plain] = ["スクリーン", "すぐ打つ"].map(|name| {
            let mut floor = passing();
            floor.foresee(&formation_of("defense", wall)).unwrap();
            floor
                .foresee(&move_of(&format!("{name}（{cast}）")))
                .unwrap()
        });
        let cast = &dots.title;
        for (all, dots) in free.iter_mut().zip([&dots, &plain]) {
            let shot = &dots.shots[0];
            if dots.passes.iter().all(|p| p.leap.is_none()) {
                let n = (shot.release / dots.every) as usize;
                let at = dots.people[&shot.by][n];
                let gaps = foes(dots, shot.by).map(|path| between(path[n], at));
                all.push(gaps.fold(f64::MAX, f64::min));
            }
        }
        let shot = &dots.shots[0];
        let pivot = Person {
            id: Id::Player(number(&"PV".into())),
            ..shot.by
        };
        // 落とされて、自分で打った。
        if shot.by == pivot {
            continue;
        }
        let path = &dots.people[&pivot];
        let caught = dots.passes.iter().rfind(|p| p.catch < shot.release);
        let caught = (caught.unwrap().catch / dots.every) as usize + 1;
        let release = (shot.release / dots.every) as usize;
        let blocked = dots.screens.iter().rfind(|s| s.from < shot.release);
        let blocked = blocked.unwrap();
        let foe = &dots.people[&blocked.on];
        let left = blocked.to - shot.release;
        assert!(left.abs() < 0.05, "{cast}: 放して {left:.2} 秒で離れる");
        for n in caught..release {
            let gap = between(path[n], foe[n]);
            let closer = (gap - between(path[n + 1], foe[n])) / dots.every;
            assert!((0.39..0.8).contains(&gap), "{cast}: 守りから {gap:.2} m");
            assert!(
                closer < 0.3 || gap > 0.55,
                "{cast}: {gap:.2} m で、守りへ {closer:.1} m/秒"
            );
        }
        let seen = |p: [f64; 2]| {
            let [deep, aside] = seen_from(p, dots.goal);
            aside.atan2(deep)
        };
        let [shooter, by, on] = [&dots.people[&shot.by], path, foe].map(|p| seen(p[release]));
        assert!(
            (shooter - by) * (by - on) > 0.0,
            "{cast}: ふさぐ人の脇を抜けずに打つ"
        );
    }
    let [with, without] = free.map(|all| all.iter().sum::<f64>() / all.len() as f64);
    assert!(with > without + 0.3, "{with:.2} と {without:.2} m");
}

/// 選べば、打つ人は打つのと同じに跳んで、宙からポストへ出し、受けたポストが打つ。
/// 打つと見て跳んだ守りがいれば、棒人形でも跳ぶ。
#[test]
fn a_shooter_can_drop_the_ball_to_the_pivot() {
    let (defense, _, moves) = read();
    let feed = order(json!({"do": "feed", "to": "PV"}));
    let (mut shot, mut fooled) = (0, 0);
    for name in names(&defense) {
        let mut warm = passing();
        warm.foresee(&formation_of("defense", name)).unwrap();
        for m in &moves {
            let mut floor = warm.clone();
            floor.order(&feed).unwrap();
            let dots = floor.foresee(&move_of(&m.name)).unwrap();
            let at = &dots.title;
            let Some(n) = dots.passes.iter().position(|p| p.leap.is_some()) else {
                assert!(!dots.fouls.is_empty(), "{at}: 出さない");
                continue;
            };
            let (pass, leap) = (&dots.passes[n], dots.passes[n].leap.unwrap());
            assert_eq!(pass.to.id, Id::Player(number(&"PV".into())), "{at}");
            assert!(dots.shots.iter().all(|s| s.release > pass.catch), "{at}");
            assert!(leap.takeoff < pass.release && pass.release < leap.landing);
            let (play, ..) = sticks(&dots);
            let blocks = play.actions.iter().filter_map(|a| match a.kind {
                Kind::Block { by, raise, .. } if raise < pass.catch => Some(by),
                _ => None,
            });
            let blocks: Vec<_> = blocks.filter(|by| pass.block == Some(*by)).collect();
            assert_eq!(blocks.len(), usize::from(pass.block.is_some()), "{at}");
            fooled += blocks.len();
            // 受けた人が打っても、出した人は、急には止まらない。
            let track = &dots.people[&pass.by];
            let from = (pass.release / dots.every) as usize;
            for w in track[from..].windows(3).take((1.0 / dots.every) as usize) {
                let turned: Vec<f64> = (0..2)
                    .map(|i| (w[2][i] - 2.0 * w[1][i] + w[0][i]) / dots.every)
                    .collect();
                let sudden = turned[0].hypot(turned[1]);
                assert!(
                    sudden < 1.0,
                    "{at}: 出した人が、1 コマで秒速 {sudden:.1} m 変わる"
                );
            }
            shot += usize::from(dots.fouls.is_empty() && dots.shots[0].by == pass.to);
        }
    }
    assert!(shot > 30 && fooled > 10, "{shot} と {fooled}");
}

/// 狙う所を選び直すと、ポストへ出すのをやめて打つ。
#[test]
fn choosing_a_corner_takes_back_the_drop() {
    let mut floor = passing();
    let feed = order(json!({"do": "feed", "to": "PV"}));
    let aim = order(json!({"do": "aim", "to": "near_high"}));
    for ask in [&feed, &aim] {
        floor.order(ask).unwrap();
    }
    let dots = floor.foresee(&move_of("スクリーン（右バック）")).unwrap();
    assert!(dots.passes.iter().all(|p| p.leap.is_none()));
    assert_eq!(
        dots.shots[0].by.id,
        Id::Player(number(&"RB".into())),
        "{dots:?}"
    );
}

/// 打つ人が自分へ出すように選ばれていても、選ばれていないのと同じに、打てなければ味方へ出す。
#[test]
fn a_drop_to_the_shooter_changes_nothing() {
    let (defense, _, moves) = read();
    let mut gives = 0;
    for name in names(&defense) {
        let mut warm = passing();
        warm.foresee(&formation_of("defense", name)).unwrap();
        for m in &moves {
            let [from, shooter] = &m.steps.last().unwrap().pass;
            let [from, by] = [from, shooter].map(|name| Id::Player(number(name)));
            let feed = order(json!({"do": "feed", "to": shooter}));
            let mut chosen = warm.clone();
            chosen.order(&feed).unwrap();
            // 打つ人が受けたパスの、次のパス。
            let [with, without] = [chosen, warm.clone()].map(|mut floor| {
                let passes = floor.foresee(&move_of(&m.name)).unwrap().passes;
                let to_shoot = |p: &steps::Pass| (p.by.id, p.to.id) == (from, by);
                let next = passes.iter().position(to_shoot).unwrap() + 1;
                passes.get(next).map(|p| (p.by.id, p.to.id, p.release))
            });
            if without.is_some_and(|(who, ..)| who == by) {
                assert_eq!(with, without, "{name}・{}", m.name);
                gives += 1;
            }
        }
    }
    assert!(gives > 0, "どれも、打てないと見なかった");
}

/// ポストがボールを持っている所から始めても、ポストは、出した後で道をふさぎに入る。
#[test]
fn the_pivot_screens_after_passing() {
    let (.., moves) = read();
    let id = |name: &String| Id::Player(number(name));
    for m in moves.iter().filter(|m| m.steps[0].screen.is_some()) {
        let mut floor = floor();
        let pass = order(json!({"do": "pass", "to": "PV"}));
        let first = floor.foresee(&pass).unwrap().passes;
        assert_eq!(first.last().unwrap().to.id, id(&"PV".into()));
        let dots = floor.foresee(&move_of(&m.name)).unwrap();
        let ends = m.steps[0].pass.each_ref().map(id);
        let last = dots.passes.iter().find(|p| [p.by.id, p.to.id] == ends);
        let last = last.unwrap_or_else(|| panic!("{}: {:?}", m.name, dots.passes));
        let pivot = Person {
            id: id(&"PV".into()),
            ..last.to
        };
        let gap = |n: usize| {
            let [a, b] = [last.to, pivot].map(|who| dots.people[&who][n]);
            (a[0] - b[0]).hypot(a[1] - b[1])
        };
        let caught = (last.catch / dots.every) as usize;
        let near = (caught..caught + 20).map(gap).fold(f64::INFINITY, f64::min);
        assert!(near < 2.5, "{}: 一番近くで {near:.1} m", m.name);
    }
}

/// 選んだ後に攻めの並びが替わっても、次に打つ人は、ポストへ出す。
#[test]
fn the_drop_outlives_the_formation() {
    let mut floor = passing();
    floor.foresee(&formation_of("attack", "2-4")).unwrap();
    let feed = order(json!({"do": "feed", "to": "PV"}));
    floor.order(&feed).unwrap();
    let dots = floor.foresee(&move_of("スクリーン（右バック）")).unwrap();
    assert!(dots.passes.iter().any(|p| p.leap.is_some()), "{dots:?}");
}

/// 走り込んでから味方へ出した人は、止まってから、だんだん速くなって戻る。パスを回す間に少し前へ出た人は、歩いて戻る。
#[test]
fn a_passer_hurries_back_when_far_from_home() {
    let mut floor = floor();
    let around = floor.foresee(&Order::Circulate).unwrap();
    let ran = floor.foresee(&move_of("すぐ打つ（右バック）")).unwrap();
    let mut seen = [0; 2];
    for dots in [&around, &ran] {
        // 打った後は、攻守が入れ替わって走る。
        let end = dots.shots.first().map_or(long(dots), |s| s.release);
        for pass in dots.passes.iter().filter(|p| p.release + 3.0 < end) {
            let path = &dots.people[&pass.by];
            let n = |t: f64| (t / dots.every) as usize;
            let far = |n: usize| from_goal(path[n], dots.goal);
            let thrown = n(pass.release);
            let until = n(pass.release + 3.0);
            let front = (thrown..=until).min_by(|a, b| far(*a).total_cmp(&far(*b)));
            let front = front.unwrap();
            let deep = (front..=until).max_by(|a, b| far(*a).total_cmp(&far(*b)));
            let deep = deep.unwrap();
            let back = far(deep) - far(front);
            let paces: Vec<f64> = (front..deep)
                .map(|n| (far(n + 1) - far(n)) / dots.every)
                .collect();
            let top = paces.iter().copied().fold(0.0, f64::max);
            let at = format!("{}: {:.1} 秒に出した人", dots.title, pass.release);
            // 試合の一番速いとき（深さの向き）は、4 m より長く戻る人の 4 分の 1 が 2.1 m/秒より遅く、
            // 5 m より長く戻る人の 4 分の 1 が 3.2 m/秒より速い。ならさずに見るので、上は 0.1 広い。
            if back > 4.0 {
                assert!((2.1..3.3).contains(&top), "{at}: {top:.2} m/秒");
                for two in paces.windows(2) {
                    let more = (two[1] - two[0]) / dots.every;
                    assert!(more < 4.0, "{at}: 急に {more:.1} m/秒² で速くなる");
                }
                seen[1] += 1;
            } else if (0.2..0.8).contains(&back) {
                assert!(top < 1.3, "{at}: {top:.2} m/秒");
                seen[0] += 1;
            }
        }
    }
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
}

/// 戻っている途中で次のパスを出された人は、その場で急に止まらず、勢いを止めてから受けに入る。
#[test]
fn a_passer_called_on_the_way_back_brakes_first() {
    let mut floor = floor();
    let dots = floor.foresee(&move_of("ユーゴ（左バックに預ける）"));
    let dots = dots.unwrap();
    let end = dots.shots[0].release;
    let mut seen = 0;
    for pass in dots.passes.iter().filter(|p| p.catch < end) {
        let path = &dots.people[&pass.to];
        let far = |n: usize| from_goal(path[n], dots.goal);
        let back = |n: usize| (far(n + 1) - far(n)) / dots.every;
        let thrown = (pass.release / dots.every) as usize;
        if back(thrown - 1) > 2.0 {
            let (t, still) = (pass.release, back(thrown + 2));
            assert!(still > 0.5, "{t:.1} 秒に出された人: {still:.2} m/秒");
            seen += 1;
        }
    }
    assert!(seen > 0);
}

/// 跳んで打つ人は、投げる手と反対の足で踏み切る。
#[test]
fn a_shooter_waits_for_the_take_off_foot() {
    let (.., moves) = read();
    for name in ["6-0", "5-1", "3-2-1", "3-3", "マンツーマン"] {
        let mut jumped = 0;
        for (warm, paces, _) in circulating().filter(|(.., wall)| wall == name) {
            for m in &moves {
                let mut floor = warm.clone();
                let dots = floor.foresee(&move_of(&m.name)).unwrap();
                let at = format!("{}・{paces} 歩", dots.title);
                let shot = dots.shots.first();
                if let Some(foul) = dots.fouls.first()
                    && shot.is_none_or(|s| foul.at < s.release)
                {
                    continue;
                }
                let shot = shot.unwrap();
                let Some(leap) = &shot.leap else { continue };
                let plant = leap.takeoff - jump::PLANT_TO_TAKEOFF;
                let caught = dots.passes.iter().rfind(|p| p.catch < plant).unwrap().catch;
                // 試合で跳んで打った人は、受けてから放すまで 0.97 / 1.33 / 1.97 秒（四分位）。走って受けた人は 0.87 / 1.03 / 1.53 秒。
                let long = shot.release - caught;
                assert!((0.8..2.0).contains(&long), "{at}: {long:.2} 秒");
                let play = dots.play();
                let body = &play["people"][shot.by.to_string()];
                let left = ["RB", "RW"].contains(&dots.names[&shot.by].as_str());
                assert_eq!(body.get("throwing_hand"), left.then_some(&json!("left")));
                let feet = body["feet"].as_array();
                let feet = feet.unwrap().iter();
                let after = |f: &&Value| {
                    let down = f["down"].as_f64().unwrap();
                    caught < down && down < plant + 0.001
                };
                let trod: Vec<_> = feet.filter(after).map(|f| &f["foot"]).collect();
                let foot = if left { "right" } else { "left" };
                assert_eq!(**trod.last().unwrap(), json!(foot), "{at}");
                assert!(trod.len() <= 3, "{at}: {trod:?}");
                jumped += 1;
            }
        }
        assert!(jumped > 3, "{name}: {jumped}");
    }
}

/// 守りは、パスを出す人が構えた少し後、ボールが出る前に、急に速くならずに動き出す。
#[test]
fn defenders_start_after_the_wind_up() {
    let spots = |floor: &mut Floor| -> Vec<[f64; 2]> {
        let people = floor.view().defense.people;
        people.into_iter().map(|(_, p)| p).collect()
    };
    // 出す相手だけが違う 2 つの図は、相手を見て動き出すまで、同じ動きをする。
    let mut floors = ["LB", "RB"].map(|to| {
        let mut floor = floor();
        for _ in 0..(5.0 / TICK) as u32 {
            floor.step(TICK);
        }
        floor.order(&Order::Pass { to: to.into() }).unwrap();
        floor
    });
    let (mut moved, mut thrown) = (None, None);
    let mut was = spots(&mut floors[0]);
    let mut speeds = vec![0.0; was.len()];
    for n in 1..60 {
        let t = f64::from(n) * TICK;
        floors.iter_mut().for_each(|f| f.step(TICK));
        let [a, b] = floors.each_mut().map(|f| (spots(f), f.view().ball));
        if moved.is_none() && a.0 != b.0 {
            moved = Some(t);
        }
        if thrown.is_none() && a.1 != b.1 {
            thrown = Some(t);
        }
        for (w, speed) in speeds.iter_mut().enumerate() {
            let now = between(a.0[w], was[w]) / TICK;
            assert!(now - *speed < 0.1, "{t:.2} 秒: {speed:.2} から {now:.2}");
            *speed = now;
        }
        was = a.0;
    }
    let (moved, thrown) = (moved.unwrap(), thrown.unwrap());
    assert!((moved - 0.2).abs() < 0.04, "{moved:.2} 秒");
    assert!((thrown - 0.33).abs() < 0.04, "{thrown:.2} 秒");
}

/// 前の動きの途中で頼んだ動きは、いつ頼んでも、最後のシュートまで行く。
#[test]
fn a_move_asked_for_during_another_is_not_lost() {
    for ticks in (0..300).step_by(10) {
        let mut floor = passing();
        floor.order(&move_of("すぐ打つ（左バック）")).unwrap();
        for _ in 0..ticks {
            floor.step(TICK);
        }
        let dots = floor.foresee(&move_of("すぐ打つ（右バック）")).unwrap();
        let last = dots.shots.last().map(|s| s.by.id);
        assert_eq!(last, Some(Id::Player(5)), "{ticks} 刻みの後");
    }
}

/// 画面の 1 枚目は 0 秒で来る。
#[test]
fn a_frame_of_no_time_changes_nothing() {
    let after = |first: bool| {
        let mut floor = floor();
        if first {
            floor.step(0.0);
        }
        floor.order(&move_of("ユーゴ（左バックに預ける）")).unwrap();
        for _ in 0..300 {
            floor.step(TICK);
        }
        format!("{:?}", floor.view().attack)
    };
    assert_eq!(after(true), after(false));
}

/// 打つ人が持っている間に、並びを直して動きが消えても、ボールは止まらない。
#[test]
fn a_shooter_whose_move_is_dropped_still_lets_go() {
    let drag = json!({"do": "drag", "side": "attack", "who": "PV", "to": [31.0, 8.0]});
    for ticks in (0..240).step_by(2) {
        let mut floor = passing();
        floor.order(&move_of("すぐ打つ（左バック）")).unwrap();
        for _ in 0..ticks {
            floor.step(TICK);
        }
        floor.order(&order(drag.clone())).unwrap();
        floor.order(&Order::Drop { side: Side::Attack }).unwrap();
        let (mut was, mut still) = (floor.view().ball, 0.0);
        for _ in 0..(16.0 / TICK) as u32 {
            floor.step(TICK);
            let ball = floor.view().ball;
            still = if ball == was { still + TICK } else { 0.0 };
            was = ball;
            // つかまれた人は、投げる人が来るまで、持って待つ。
            assert!(still < 5.0, "{ticks} 刻みの後: {ball:?}");
        }
    }
}

/// 審判の、そのとき攻めているゴールから見た深さと横。横は、攻守が入れ替わっても符号が替わらない向き。
fn seen_from([x, y]: [f64; 2], goal: [f64; 2]) -> [f64; 2] {
    [
        (x - goal[0]).abs() * if (0.0..=40.0).contains(&x) { 1.0 } else { -1.0 },
        y - 10.0,
    ]
}

/// 審判は選手を間に挟んで対角線に立ち、攻守が入れ替わると、左右を替えずに役だけを替える。
#[test]
fn referees_keep_their_sides_and_change_roles() {
    let mut floor = floor();
    let roles = |floor: &mut Floor| {
        let view = floor.view();
        let goal = view.goal;
        let [a, b] = [0, 1].map(|n| seen_from(view.referees[n], goal));
        let six = view.attack.unwrap().people;
        let mut deep: Vec<f64> = six.iter().map(|(_, p)| seen_from(*p, goal)[0]).collect();
        deep.sort_by(|a, b| b.total_cmp(a));
        // ゴールラインの後ろの人、攻めの後ろの人。
        assert!((-0.5..0.0).contains(&a[0]), "{a:?}");
        assert!(
            (b[0] - deep[..3].iter().sum::<f64>() / 3.0 - 3.2).abs() < 0.5,
            "{b:?}"
        );
        assert!(a[1] * b[1] < -30.0, "{a:?} と {b:?}");
        [a[1], b[1]].map(f64::signum)
    };
    floor.foresee(&Order::Circulate).unwrap();
    let was = roles(&mut floor);
    let goal = floor.view().goal;
    let dots = floor.foresee(&move_of("すぐ打つ（センター）")).unwrap();
    assert_ne!(floor.view().goal, goal);
    for _ in 0..(10.0 / TICK) as u32 {
        floor.step(TICK);
    }
    // 役が替わったので、同じ側にいるのは、もう 1 つの役の人。
    let now = roles(&mut floor);
    assert_eq!(now, [was[1], was[0]]);
    // 同じ人は同じ順のままで、サイドを横切らない。
    assert_eq!(dots.referees.len(), 2);
    for path in &dots.referees {
        let side = (path[0][1] - 10.0).signum();
        assert!(path.iter().all(|[_, y]| (y - 10.0) * side > 2.0));
    }
    let steps = |path: &Vec<[f64; 2]>| {
        let steps = path.windows(2).map(|w| between(w[0], w[1]) / dots.every);
        steps.fold(0.0, f64::max)
    };
    let top = dots.referees.iter().map(steps).fold(0.0, f64::max);
    assert!((5.0..6.2).contains(&top), "{top:.1} m/秒");
}

/// つかまれて止まると、攻めの後ろの審判が笛を吹いて、投げる所へ寄り、投げる頃には離れ始める。もう 1 人に近い所なら、その人が吹き、寄らない。
#[test]
fn a_referee_comes_to_the_free_throw() {
    let (defense, _, moves) = read();
    let (mut came, mut left) = (0, 0);
    for name in names(&defense) {
        let mut warm = close();
        warm.foresee(&Order::Circulate).unwrap();
        warm.foresee(&formation_of("defense", name)).unwrap();
        for m in &moves {
            let dots = warm.clone().foresee(&move_of(&m.name)).unwrap();
            let Some(foul) = dots.fouls.first() else {
                continue;
            };
            let mut after = dots.passes.iter().filter(|p| p.release > foul.at);
            let throw = after.nth(1).unwrap();
            let n = |t: f64| (t / dots.every) as usize;
            let spot = dots.people[&throw.by][n(throw.release)];
            let gap = |r: usize, t: f64| between(dots.referees[r][n(t)], spot);
            let deep = |r: usize| seen_from(dots.referees[r][n(foul.at)], dots.goal)[0];
            let court = usize::from(deep(0) < deep(1));
            let while_waiting = &dots.referees[court][n(foul.at)..=n(throw.release)];
            let waits = while_waiting.iter().map(|p| between(*p, spot));
            let waits = waits.fold(f64::MAX, f64::min);
            let [called, leaves] = [foul.at, throw.release + 2.0].map(|t| gap(court, t));
            let at = format!("{}: {called:.1} → {waits:.1} → {leaves:.1} m", dots.title);
            if called <= gap(1 - court, foul.at) {
                assert_eq!(foul.referee, Some(court), "{at}");
                // 角や、間に選手がいる所へは、寄り切る前に投げられる。
                assert!((2.2..4.0).contains(&waits), "{at}");
                assert!(called > waits + 0.3 && leaves > waits + 0.3, "{at}");
                came += 1;
            } else {
                assert_eq!(foul.referee, Some(1 - court), "{at}");
                assert!(waits > 7.0, "{at}");
                left += 1;
            }
        }
    }
    assert!(came > 5 && left > 1, "{came} と {left}");
}

/// 線を越えたか、入ったか、キーパーが収めると、審判の 1 人が、どちらのボールで続くかを示す。得点とスローオフだけ、笛を吹く。
#[test]
fn a_referee_shows_who_has_the_ball_next() {
    let mut seen = BTreeMap::new();
    for (aim, guard, name) in [
        ("far_low", "near_high", "ユーゴ（左サイドに預ける）"),
        ("wide", "near_high", "ユーゴ（左サイドに預ける）"),
        ("far_high", "far_high", "ユーゴ（左サイドに預ける）"),
        ("far_low", "near_high", "ユーゴ（右バックに預ける）"),
        ("wide", "near_high", "ユーゴ（右バックに預ける）"),
    ] {
        let mut floor = facing(aim, guard);
        floor.foresee(&formation_of("defense", "6-0")).unwrap();
        // 攻守が替わって、反対のゴールでも。
        let dots = floor
            .foresee_all(&[move_of(name), move_of("すぐ打つ（左バック）")])
            .unwrap();
        let play = play::parse(&dots.play().to_string()).unwrap();
        let motion = Motion::new(&play);
        let mut scored = None;
        for signal in &play.signals {
            let what = format!("{aim} {name}: {signal:?}");
            let [x, sideways] = match play.state.positions.end(signal.goal) {
                End::X0 => [0.0, -1.0],
                End::X40 => [40.0, 1.0],
            };
            let one = |t: f64, n: usize| motion.at(signal.at + t).referees[n].clone();
            let up = |t: f64, n: usize| {
                let man = one(t, n);
                let high = |hand: &&Point3| hand[2] > man.head[2] + 0.4;
                man.hand.iter().filter(high).count()
            };
            let blows = |t: f64, n: usize| {
                let man = one(t, n);
                man.hand.iter().any(|hand| far(*hand, man.head) < 0.2)
            };
            // 肩から手までが、`way` へどれだけ伸びているか。
            let reach = |t: f64, way: &dyn Fn(Point3) -> [f64; 2]| {
                let man = one(t, signal.referee);
                let [a, b] = way(man.hips);
                let long = |s: usize| {
                    let [dx, dy] = [0, 1].map(|k| man.hand[s][k] - man.shoulder[s][k]);
                    (dx * a + dy * b) / a.hypot(b)
                };
                [0, 1].map(long).into_iter().filter(|r| *r > 0.6).count()
            };
            let (by, other) = (signal.referee, 1 - signal.referee);
            let deep = |n: usize| (one(0.0, n).hips[0] - x).abs();
            match signal.shows {
                Sign::Goal => {
                    assert!(deep(by) < 1.0, "{what}");
                    assert_eq!([0.5, 0.95, 1.9].map(|t| up(t, by)), [0, 1, 0], "{what}");
                    assert_eq!(
                        [0.2, 1.2, 1.95, 2.5].map(|t| blows(t, by)),
                        [false, true, true, false]
                    );
                    scored = Some(by);
                }
                Sign::ThrowOff => {
                    assert_eq!(scored.take(), Some(by), "{what}");
                    assert!(blows(0.2, by) && up(0.2, by) == 0, "{what}");
                }
                Sign::ThrowIn => {
                    assert_eq!(reach(1.5, &|_| [sideways, 0.0]), 2, "{what}");
                    assert!(!blows(1.5, by), "{what}");
                }
                Sign::GoalkeeperThrow => {
                    assert!(deep(by) < deep(other), "{what}");
                    let area = |[a, b, _]: Point3| [x - 3.0 * sideways - a, 10.0 - b];
                    assert_eq!(reach(1.1, &area), 1, "{what}");
                    assert!(!blows(1.1, by), "{what}");
                }
                Sign::FreeThrow | Sign::PassivePlay => panic!("{what}"),
            }
            for t in [0.2, 0.95, 1.2, 1.95] {
                assert!(up(t, other) == 0 && !blows(t, other), "{what}");
            }
            *seen.entry(format!("{:?}", signal.shows)).or_insert(0) += 1;
        }
    }
    let all = ["Goal", "GoalkeeperThrow", "ThrowIn", "ThrowOff"];
    assert!(seen.keys().eq(all.iter()), "{seen:?}");
}

/// スローインへ走る人がゴールラインの後ろの審判の所を通ると、審判は脇へ寄り、通り過ぎたら立つ所へ戻る。
#[test]
fn the_goal_line_referee_steps_aside_and_comes_back() {
    let (.., moves) = read();
    let mut seen = 0;
    for m in &moves {
        let dots = floor().foresee(&round_of(&m.name)).unwrap();
        let Some(picked) = &dots.shots[0].restart else {
            continue;
        };
        let Some(throw) = dots.passes.iter().find(|p| p.release > picked.at) else {
            continue;
        };
        let [from, to] = [picked.at, throw.release].map(|t| (t / dots.every) as usize);
        let runner = &dots.people[&picked.by];
        let deep = |n: usize| seen_from(dots.referees[n][from], dots.goal)[0];
        let referee = &dots.referees[usize::from(deep(1) < deep(0))];
        let stood = referee[from];
        let passes_by = (from..to).any(|n| between(stood, runner[n]) < 0.5);
        let behind = seen_from([picked.point[0], picked.point[1]], dots.goal)[0] < 0.0;
        if After::of(&dots.shots[0]) != After::ThrowIn || !behind || !passes_by {
            continue;
        }
        let what = &dots.title;
        let moved = |n: usize| between(referee[n], stood);
        let nearest = (from..to).map(|n| between(referee[n], runner[n]));
        let nearest = nearest.fold(f64::MAX, f64::min);
        let most = (from..to).map(moved).fold(0.0, f64::max);
        assert!((0.7..1.5).contains(&nearest), "{what}: {nearest:.2} m");
        assert!((0.3..1.2).contains(&most), "{what}: {most:.2} m");
        assert!(moved(to) < 0.05, "{what}: {:.2} m", moved(to));
        seen += 1;
    }
    assert!(seen > 0);
}

/// 審判は、選手の体の中へ入らず、コートの外へも出ていかない。
#[test]
fn referees_stay_out_of_the_way() {
    let (defense, _, moves) = read();
    for (name, m) in names(&defense)
        .iter()
        .flat_map(|n| moves.iter().map(move |m| (n, m)))
    {
        let mut floor = floor();
        floor.foresee(&formation_of("defense", name)).unwrap();
        let dots = floor.foresee(&round_of(&m.name)).unwrap();
        // 並んで走り出す選手とは、ここまで近づくことがある（docs/formation.md の「審判」）。
        let least = if m.steps.iter().any(|s| s.screen.is_some()) {
            0.5
        } else {
            0.7
        };
        for path in &dots.referees {
            for (n, at) in path.iter().enumerate() {
                // よける間は、ゴールラインの後ろの空けてある所（1:1）へ下がる。
                assert!(
                    (-1.5..41.5).contains(&at[0]) && (0.5..19.5).contains(&at[1]),
                    "{at:?}"
                );
                for (who, p) in &dots.people {
                    let gap = between(p[n], *at);
                    let t = n as f64 * dots.every;
                    assert!(
                        gap > least,
                        "{name}・{}・{who}・{t:.1} 秒: {gap:.2} m",
                        m.name
                    );
                }
            }
        }
    }
}

/// 攻守を入れ替えると、12 人とも、今いる所から反対のゴールの前へ走る。
#[test]
fn both_teams_cross_the_court() {
    let (defense, attack, _) = read();
    let [deep, aside] = attack.formations[0].spots["CB"];
    let mut floor = floor();
    floor.step(TICK);
    let before = floor.view();
    assert_eq!(
        (before.goal, before.ball),
        ([0.0, 10.0], Some([deep, 10.0 + aside]))
    );
    let was: BTreeMap<String, [f64; 2]> = before
        .defense
        .people
        .iter()
        .chain(&before.attack.unwrap().people)
        .map(|(w, p)| (w.to_string(), *p))
        .collect();
    floor.order(&Order::Swap).unwrap();
    assert!(floor.recent().unwrap_err().contains("まだ無い"));
    let now = floor.view();
    assert_eq!(now.goal, [40.0, 10.0]);
    let attack: BTreeMap<_, _> = now.attack.unwrap().people.into_iter().collect();
    for (by, whom) in &defense.attack_as.unwrap() {
        assert!(between(attack[whom.as_str()], was[by]) < 1e-9, "{by}");
    }
    for _ in 0..(10.0 / TICK) as u32 {
        floor.step(TICK);
    }
    // 攻めの並びは、x = 0 を攻めていたときの、コートの中央を軸に半回転した所。
    let now = floor.view();
    // ポストだけは、そこから守りの間へ、横に動いている。
    for (w, [x, y]) in now.attack.unwrap().people {
        let p = [40.0 - x, 20.0 - y];
        if w == "PV" {
            let gone = from_goal(p, [0.0, 10.0]) - from_goal(was[w], [0.0, 10.0]);
            assert!(gone.abs() < 0.1, "{w}: {gone:.2} m");
        } else {
            assert!(between(p, was[w]) < 1e-6, "{w}");
        }
    }
    assert!(floor.foresee(&Order::Circulate).unwrap().passes.len() > 5);
}

/// 守りがボールの側へ寄ると、間にいるポストも、一緒に同じ側へ動く。マンツーマンの守りは寄らないので、見ない。
#[test]
fn the_pivot_goes_to_the_ball_side_with_the_guards() {
    let (defense, ..) = read();
    let zones = defense.formations.iter().filter(|f| f.marks.is_none());
    for name in zones.map(|f| &f.name) {
        let mut floor = floor();
        floor.foresee(&formation_of("defense", name)).unwrap();
        floor.foresee(&Order::Circulate).unwrap();
        let dots = floor.foresee(&Order::Paces { steps: 2 }).unwrap();
        let person = |n: u8| Person {
            team: dots.attack,
            id: Id::Player(n),
        };
        let pivot = &dots.people[&person(7)];
        // 左右のバックが放すときの、ポストの横。
        let when = |back: u8| {
            let by = dots.passes.iter().filter(|p| p.by == person(back));
            let at: Vec<f64> = by
                .map(|p| pivot[(p.release / dots.every) as usize][1])
                .collect();
            assert!(!at.is_empty(), "{name}: {back} 番が出さない");
            at.iter().sum::<f64>() / at.len() as f64
        };
        let side = |n: u8| dots.people[&person(n)][0][1];
        let moved = (when(3) - when(5)) * (side(3) - side(5)).signum();
        assert!((0.3..2.5).contains(&moved), "{name}: {moved:.2} m");
        for at in pivot {
            assert!(
                from_goal(*at, dots.goal) > 6.25,
                "{name}: ゴールエリアへ寄る {at:?}"
            );
        }
    }
}

/// ゴールからの距離。ゴールの前では、ゴールラインから測る。
fn from_goal([x, y]: [f64; 2], goal: [f64; 2]) -> f64 {
    (x - goal[0]).hypot(((y - goal[1]).abs() - 1.5).max(0.0))
}

fn between(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// 引っぱって直した所が、書類の形で出る。直さなければ、元の書類と同じ文面になる。
#[test]
fn dragged_spots_are_written_back() {
    let mut floor = floor();
    assert_eq!(floor.written(Side::Defense).unwrap(), DEFENSE);
    assert_eq!(floor.written(Side::Attack).unwrap(), ATTACK);
    let drag = |side: &str, who: &str, to: [f64; 2]| {
        order(json!({"do": "drag", "side": side, "who": who, "to": to}))
    };
    // x = 0 を攻めているとき、守る人の左は y の大きい側。
    floor.order(&drag("attack", "CB", [12.0, 11.0])).unwrap();
    assert_eq!(
        floor.view().attack.unwrap().dragged,
        Some(("CB", [12.0, 1.0]))
    );
    let written = floor.written(Side::Attack).unwrap();
    assert_eq!(
        written,
        ATTACK.replacen("\"CB\": [13.4, 0.0]", "\"CB\": [12.0, 1.0]", 1)
    );
    let side = Side::Attack;
    floor.order(&Order::Drop { side }).unwrap();
    // 引っぱっている間は、指の下にいる。
    floor.order(&drag("defense", "L1", [8.0, 13.0])).unwrap();
    floor.step(TICK);
    let defense = floor.view().defense;
    assert_eq!(defense.dragged, Some(("L1", [8.1, 3.0])));
    let (_, at) = defense.people.iter().find(|(w, _)| *w == "L1").unwrap();
    assert!(between(*at, [8.0, 13.0]) < 0.1, "{at:?}");
    let side = Side::Defense;
    floor.order(&Order::Drop { side }).unwrap();
    // 並びを切り替えて動いている間は、引っぱれない。
    floor.order(&formation_of("attack", "2-4")).unwrap();
    floor.step(TICK);
    floor.order(&drag("attack", "LB", [12.0, 5.0])).unwrap();
    assert_eq!(floor.view().attack.unwrap().dragged, None);
}

#[test]
fn orders_that_cannot_be_done_are_refused() {
    let mut full = floor();
    for (what, why) in [
        (formation_of("defense", "7-0"), "並び 7-0"),
        (move_of("ユ"), "動き ユ"),
        (order(json!({"do": "pass", "to": "XX"})), "XX"),
        (order(json!({"do": "feed", "to": "XX"})), "XX"),
        (Order::Paces { steps: 4 }, "3 歩まで"),
        (order(json!({"do": "guard", "to": "wide"})), "4 つの隅"),
        (order(json!({"do": "guard", "to": "lob"})), "4 つの隅"),
    ] {
        let e = full.order(&what).unwrap_err();
        assert!(e.contains(why), "{what:?}: {e}");
    }
    assert!(full.recent().unwrap_err().contains("まだ無い"));
    let (defense, ..) = read();
    let mut alone = Floor::new(vec![defense], vec![]).unwrap();
    alone.order(&formation_of("defense", "5-1")).unwrap();
    alone.step(TICK);
    assert!(alone.view().attack.is_none());
    let e = alone.foresee(&Order::Circulate).unwrap_err();
    assert!(e.contains("攻めの並び"), "{e}");
}
