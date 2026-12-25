use crate::{app::App, ui::Ui};
#[derive(Default)]
pub struct State {}
pub fn start(_: &mut App) {}
/// One plugin in the bar, ending at `right`; returns where it starts.
pub fn bar_item(_: &mut App, _: &mut Ui, right: f32, _name: &str) -> f32 {
    right
}
