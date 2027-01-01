//! ハンドボールの場面を入れると、競技規則での判定が返るモデル。
//!
//! 場面（状態・出来事・判断）を [`judge`] に渡すと、判定か、足りない判断の問いが返る。
//! 条文ごとの扱いは docs/coverage.md。

pub mod blocking;
pub mod catch_net;
pub mod court;
pub mod dots;
mod engine;
pub mod footing;
pub mod formation;
pub mod gait;
pub mod moves;
#[cfg(all(target_arch = "wasm32", feature = "page"))]
mod page;
pub mod play;
pub mod play_scene;
pub mod pose;
pub mod rebound;
pub mod ruling;
mod running;
pub mod saving;
pub mod scene;
pub mod steps;
pub mod stream;
#[cfg(test)]
mod tests;
pub mod touch;
pub mod viewer;

pub use engine::judge;
