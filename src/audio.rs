use crate::{app::App, ipc::Answer};
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String, // for the server
    pub label: String,
    pub current: bool,
}
#[derive(Default)]
pub struct State {
    pub volume: f32, // 0..1
    pub muted: bool,
    pub mic: f32,
    pub mic_muted: bool,
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
}
pub fn start(_: &mut App) {}
pub fn set_volume(_: &mut App, _v: f32, _osd: bool) {}
pub fn set_mute(_: &mut App, _on: bool, _osd: bool) {}
pub fn set_mic(_: &mut App, _v: f32) {}
pub fn set_mic_mute(_: &mut App, _on: bool, _osd: bool) {}
pub fn choose_output(_: &mut App, _name: &str) {}
pub fn choose_input(_: &mut App, _name: &str) {}
pub fn ipc(_: &mut App, _: &[&str]) -> Answer {
    None
}
