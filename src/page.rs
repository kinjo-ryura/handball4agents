//! 並びの図のページから呼ぶ入口（wasm）。点の動きを計算し、棒人形で再生する HTML にする。
//!
//! 文字を受け取る入口には、`room` で用意した場所に書き込んで、その場所と長さを渡す。
//! どの入口も、成否（1 か 0）・長さ（どちらも 4 バイト）・本文（JSON か HTML。失敗なら理由）を並べた場所を返す。
//! 返した場所は、次に呼ぶまで残る。

use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::cell::RefCell;

use crate::dots::{Floor, Order, Side};
use crate::formation::{self, Formations};
use crate::stream::{Part, Stream};
use crate::{moves, play, steps, viewer};

thread_local! {
    static FLOOR: RefCell<Option<Floor>> = const { RefCell::new(None) };
    static STREAM: RefCell<Option<Stream>> = const { RefCell::new(None) };
    static REFEREES: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
    static CALLS: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
    static COMMITTED: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
    static PASSIVE: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
    static ANSWER: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
}

/// viewer::formations_html が埋め込むデータ。
#[derive(Deserialize)]
struct Data {
    teams: Vec<Formations>,
    moves: Vec<moves::CastMove>,
}

/// 入力を書き込む場所を用意する。
#[unsafe(no_mangle)]
pub extern "C" fn room(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// 図を開く。ほかの入口（`sticks` を除く）より先に、1 回だけ呼ぶ。
///
/// # Safety
///
/// `at` から `len` バイトが、`room(len)` の返した場所であること。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn open(at: *mut u8, len: usize) -> *const u8 {
    let data = unsafe { read::<Data>(at, len) };
    let opened = data.and_then(|data| Floor::new(data.teams, data.moves));
    answer(opened.and_then(|floor| {
        FLOOR.set(Some(floor));
        with_floor(view)
    }))
}

/// 図のボタンや駒の操作（`dots::Order`）。返すのは、図に描くもの（`dots::View`）。
///
/// # Safety
///
/// `open` と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn order(at: *mut u8, len: usize) -> *const u8 {
    let order = unsafe { read::<Order>(at, len) };
    answer(order.and_then(|order| {
        with_floor(|floor| {
            floor.order(&order)?;
            view(floor)
        })
    }))
}

/// 駒の画面で、`dt` 秒進める。返すのは `order` と同じ。
#[unsafe(no_mangle)]
pub extern "C" fn step(dt: f64) -> *const u8 {
    answer(with_floor(|floor| {
        floor.step(dt);
        view(floor)
    }))
}

/// 進めずに、図に描くものを返す。
#[unsafe(no_mangle)]
pub extern "C" fn look() -> *const u8 {
    answer(with_floor(view))
}

/// 操作の後の動きを、終わるまで先に計算する。返すのは、点の動き（`steps::Dots`）。
///
/// # Safety
///
/// `open` と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn foresee(at: *mut u8, len: usize) -> *const u8 {
    let order = unsafe { read::<Order>(at, len) };
    answer(order.and_then(|order| with_floor(|floor| json(&floor.foresee(&order)?))))
}

/// 駒の画面での、直前の動き。返すのは `foresee` と同じ。
#[unsafe(no_mangle)]
pub extern "C" fn recent() -> *const u8 {
    answer(with_floor(|floor| json(&floor.recent()?)))
}

/// 図で直した後の並びを、書類の形で。`side` は、守りが 0、攻めが 1。
#[unsafe(no_mangle)]
pub extern "C" fn written(side: u32) -> *const u8 {
    let side = if side == 0 {
        Side::Defense
    } else {
        Side::Attack
    };
    answer(with_floor(|floor| floor.written(side)))
}

/// 点の動きを、棒人形で再生する HTML にする。`open` は要らない。
///
/// # Safety
///
/// `open` と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sticks(at: *mut u8, len: usize) -> *const u8 {
    let made = unsafe { text(at, len) }
        .and_then(|text| steps::parse(&text))
        .and_then(|dots| play::parse(&dots.play().to_string()))
        .map(|play| viewer::html(&play));
    answer(made)
}

/// 続けて見せる動きを始める。並びと動きは、formations/ のもの。
#[unsafe(no_mangle)]
pub extern "C" fn begin() -> *const u8 {
    let made = || {
        let defense = formation::parse(include_str!("../formations/defense.json"))?;
        let attack = formation::parse(include_str!("../formations/attack.json"))?;
        let moves = moves::cast_all(
            &moves::parse(include_str!("../formations/moves.json"))?,
            &attack,
        )?;
        Stream::new(Floor::new(vec![defense, attack], moves)?)
    };
    answer(made().map(|stream| {
        STREAM.set(Some(stream));
        String::new()
    }))
}

/// 始めから数えて `from` コマ目より後を、出さなかったことにする。次の `more` は、そこから続ける。
#[unsafe(no_mangle)]
pub extern "C" fn back(from: u32) {
    STREAM.with_borrow_mut(|stream| {
        if let Some(stream) = stream {
            stream.back(from.into());
        }
    });
}

/// 操作（`dots::Order` の並び。空でもよい）をして、`seconds` 秒より長い続きを出す。`begin` の後に呼ぶ。
/// 返す本文は `stream::Part::numbers`。
///
/// # Safety
///
/// `open` と同じ。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn more(at: *mut u8, len: usize, seconds: f64) -> *const u8 {
    let orders = unsafe { read::<Vec<Order>>(at, len) };
    answer(orders.and_then(|orders| with_stream(|stream| stream.more(&orders, seconds))))
}

/// 直前の `more` が出したコマの、審判 2 人。返す本文は `stream::Part::referee_numbers`。
#[unsafe(no_mangle)]
pub extern "C" fn referees() -> *const u8 {
    answer(Ok(REFEREES.take()))
}

/// 直前の `more` が出したコマの、審判が笛と腕で示していること。返す本文は `stream::Part::call_numbers`。
#[unsafe(no_mangle)]
pub extern "C" fn calls() -> *const u8 {
    answer(Ok(CALLS.take()))
}

/// 直前の `more` が出したコマで、今頼んだ動きが、始まらずに待つか。返す本文は `stream::Part::committed_numbers`。
#[unsafe(no_mangle)]
pub extern "C" fn committed() -> *const u8 {
    answer(Ok(COMMITTED.take()))
}

/// 直前の `more` が出したコマの、パッシブプレーの予告合図。返す本文は `stream::Part::passive_numbers`。
#[unsafe(no_mangle)]
pub extern "C" fn passive() -> *const u8 {
    answer(Ok(PASSIVE.take()))
}

fn with_stream(run: impl FnOnce(&mut Stream) -> Result<Part, String>) -> Result<Vec<u8>, String> {
    let bytes = |numbers: Vec<f32>| numbers.into_iter().flat_map(f32::to_le_bytes).collect();
    STREAM.with_borrow_mut(|stream| {
        let part = run(stream.as_mut().ok_or("動きがまだ始まっていません")?)?;
        REFEREES.set(bytes(part.referee_numbers()));
        CALLS.set(bytes(part.call_numbers()));
        COMMITTED.set(bytes(part.committed_numbers()));
        PASSIVE.set(bytes(part.passive_numbers()));
        Ok(bytes(part.numbers()))
    })
}

unsafe fn text(at: *mut u8, len: usize) -> Result<String, String> {
    let input = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, len)) };
    String::from_utf8(input.into_vec()).map_err(|e| e.to_string())
}

unsafe fn read<T: DeserializeOwned>(at: *mut u8, len: usize) -> Result<T, String> {
    let text = unsafe { text(at, len) }?;
    serde_json::from_str(&text).map_err(|e| format!("図からの指示が読めません: {e}"))
}

fn json(value: &impl serde::Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| e.to_string())
}

fn view(floor: &mut Floor) -> Result<String, String> {
    json(&floor.view())
}

fn with_floor(run: impl FnOnce(&mut Floor) -> Result<String, String>) -> Result<String, String> {
    FLOOR.with_borrow_mut(|floor| run(floor.as_mut().ok_or("図がまだ開いていません")?))
}

fn answer(made: Result<impl Into<Vec<u8>>, String>) -> *const u8 {
    let (ok, body) = match made {
        Ok(body) => (1u32, body.into()),
        Err(why) => (0, why.into_bytes()),
    };
    ANSWER.with_borrow_mut(|out| {
        out.clear();
        out.extend(ok.to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out.as_ptr()
    })
}
