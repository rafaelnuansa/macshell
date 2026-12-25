use crate::{app::App, ui::Ui};
#[derive(Default)]
pub struct State {}
pub fn start(_: &mut App) {}
/// Draws itself in the bar, ending at `right`; returns where it starts.
pub fn bar_item(_: &mut App, _: &mut Ui, right: f32) -> f32 {
    right
}
