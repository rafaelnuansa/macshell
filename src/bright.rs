use crate::{app::App, ipc::Answer};
#[derive(Default)]
pub struct State {
    pub present: bool,
    pub level: f32, // 0..1
}
pub fn start(_: &mut App) {}
pub fn set(_: &mut App, _v: f32, _osd: bool) {}
pub fn ipc(_: &mut App, _: &[&str]) -> Answer {
    None
}
