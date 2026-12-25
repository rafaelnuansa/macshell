use crate::app::App;
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Wifi {
    pub ssid: String,
    pub signal: u8, // 0..100
    pub secure: bool,
    pub known: bool, // has a saved password
    pub active: bool,
}
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Bt {
    pub address: String,
    pub name: String,
    pub icon: String, // BlueZ icon name, e.g. "audio-headset"
    pub battery: Option<u8>,
    pub paired: bool,
    pub connected: bool,
}
#[derive(Default)]
pub struct State {
    pub wifi_on: bool,
    pub wired: bool,
    pub ssid: String, // of the connected network, else empty
    pub signal: u8,
    pub networks: Vec<Wifi>, // from the last scan, best first
    pub scanning: bool,
    /// SSID being joined, and the last error
    pub joining: String,
    pub error: String,
    pub bt_present: bool,
    pub bt_on: bool,
    pub devices: Vec<Bt>, // paired first
    pub discovering: bool,
}
pub fn start(_: &mut App) {}
pub fn set_wifi(_: &mut App, _on: bool) {}
/// Looks for networks again; `networks` fills in later
pub fn scan(_: &mut App) {}
/// `password`: None for known and open networks
pub fn join(_: &mut App, _ssid: &str, _password: Option<&str>) {}
pub fn leave(_: &mut App) {}
pub fn forget(_: &mut App, _ssid: &str) {}
pub fn set_bt(_: &mut App, _on: bool) {}
pub fn discover(_: &mut App, _on: bool) {}
/// Connects (pairing first when needed) or disconnects
pub fn bt_connect(_: &mut App, _address: &str, _on: bool) {}
pub fn bt_forget(_: &mut App, _address: &str) {}
