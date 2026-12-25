use crate::{app::App, ipc::Answer};
#[derive(Default)]
pub struct State {}
pub fn start(_: &mut App) {}
pub fn ipc(_: &mut App, _: &[&str]) -> Answer {
    None
}
pub fn bar_item(_: &mut App, _: &mut crate::ui::Ui, right: f32) -> f32 {
    right
}
