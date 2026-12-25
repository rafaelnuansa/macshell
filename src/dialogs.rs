use crate::{app::App, ipc::Answer};
#[derive(Default)]
pub struct State {}
pub fn start(_: &mut App) {}
pub fn ipc(_: &mut App, _: &[&str]) -> Answer {
    None
}
/// One of "about", "forcequit", "restart", "shutdown", "logout", "trash"
pub fn show(_: &mut App, _what: &str) {}
