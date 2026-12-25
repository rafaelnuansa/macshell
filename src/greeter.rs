use crate::{app::App, ipc::Answer};
#[derive(Default)]
pub struct State {}
pub fn start(_: &mut App) {}
pub fn ipc(_: &mut App, _: &[&str]) -> Answer {
    None
}
pub fn outputs_changed(_: &mut App) {}
