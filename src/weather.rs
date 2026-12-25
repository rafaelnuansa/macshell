//! Weather from Open-Meteo. The city comes from Settings, or else from the time zone; nothing
//! looks up where this computer really is. Fetched only while someone looks at it.
use crate::app::{App, output};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub struct Day {
    pub name: String, // "Mon"
    pub code: i64,
    pub max: f64,
    pub min: f64,
}
pub struct Now {
    pub city: String,
    pub temp: f64, // °C, as all here
    pub code: i64,
    pub day: bool,
    pub forecast: Vec<Day>,
}
#[derive(Default)]
pub struct State {
    pub now: Option<Now>,
    /// Why there is none
    pub error: String,
    pub busy: bool,
    at: Option<Instant>,
}
pub fn start(_: &mut App) {}

/// The place to look up: the chosen city or the one of the time zone
pub fn city(a: &App) -> String {
    let c = a.store.str("weather", "city", "");
    if !c.is_empty() {
        return c.into();
    }
    let zone = std::fs::read_link("/etc/localtime").unwrap_or_default();
    zone.file_name().map_or(String::new(), |n| n.to_string_lossy().replace('_', " "))
}
/// Looks a city up and shows its weather from now on; empty: back to the time zone
pub fn set_place(a: &mut App, query: &str) {
    a.set("weather", "city", query.trim().into());
    let s = &mut a.s.weather;
    (s.now, s.at, s.error) = (None, None, String::new());
    refresh(a);
}
/// Something shows the weather: call it now and then, it fetches when what it has is old.
pub fn shown(a: &mut App) {
    if a.s.weather.at.is_none_or(|t| t.elapsed() > Duration::from_secs(1800)) {
        refresh(a);
    }
}
fn refresh(a: &mut App) {
    let query = city(a);
    if query.is_empty() || a.s.weather.busy {
        return;
    }
    a.s.weather.busy = true;
    let known = a.store.get("weather", "place").clone();
    let q = query.clone();
    a.bg(move || fetch(&q, known), move |a, r| {
        if city(a) != query {
            // Changed meanwhile
            a.s.weather.busy = false;
            return refresh(a);
        }
        let s = &mut a.s.weather;
        s.busy = false;
        match r {
            Ok((place, now)) => {
                (s.now, s.at, s.error) = (Some(now), Some(Instant::now()), String::new());
                if *a.store.get("weather", "place") != place {
                    a.set("weather", "place", place);
                }
            }
            Err(e) => s.error = e,
        }
        a.redraw_all();
    });
}
fn get(url: &str, name: &str) -> Result<Value, String> {
    let name = format!("name={name}");
    let mut args = vec!["curl", "-sf", "--max-time", "10", url];
    if name.len() > 5 {
        args.extend(["--get", "--data-urlencode", &name]);
    }
    let (t, ok) = output(&args);
    if !ok {
        return Err("No connection to the weather service".into());
    }
    serde_json::from_str(&t).map_err(|e| e.to_string())
}
fn fetch(query: &str, known: Value) -> Result<(Value, Now), String> {
    let place = if known["query"] == query {
        known
    } else {
        let v = get("https://geocoding-api.open-meteo.com/v1/search?count=1&language=en&format=json", query)?;
        let p = &v["results"][0];
        if p.is_null() {
            return Err(format!("No city named “{query}”"));
        }
        json!({ "query": query, "name": p["name"], "latitude": p["latitude"], "longitude": p["longitude"] })
    };
    let v = get(&format!("https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=5", place["latitude"], place["longitude"]), "")?;
    let (c, d) = (&v["current"], &v["daily"]);
    let forecast = d["time"].as_array().into_iter().flatten().enumerate().map(|(i, t)| {
        let n: Vec<i64> = t.as_str().unwrap_or("").split('-').filter_map(|n| n.parse().ok()).collect();
        let name = if n.len() == 3 { crate::center::WEEK[crate::center::weekday(crate::center::day_number(n[0], n[1], n[2])) as usize] } else { "" };
        Day { name: name.into(), code: d["weather_code"][i].as_i64().unwrap_or(0), max: d["temperature_2m_max"][i].as_f64().unwrap_or(0.), min: d["temperature_2m_min"][i].as_f64().unwrap_or(0.) }
    }).collect();
    let now = Now { city: place["name"].as_str().unwrap_or(query).into(), temp: c["temperature_2m"].as_f64().ok_or("Unexpected answer")?, code: c["weather_code"].as_i64().unwrap_or(0), day: c["is_day"] == 1, forecast };
    Ok((place, now))
}

/// "24°", in the unit of the settings
pub fn degrees(a: &App, celsius: f64) -> String {
    let t = if a.store.bool("weather", "fahrenheit", false) { celsius * 1.8 + 32. } else { celsius };
    format!("{}°", t.round() as i64)
}
pub fn icon(code: i64, day: bool) -> &'static str {
    match code {
        ..=1 => if day { "sunny" } else { "bedtime" },
        2 => if day { "partly_cloudy_day" } else { "partly_cloudy_night" },
        3 => "cloud",
        ..=48 => "foggy",
        71..=77 | 85 | 86 => "weather_snowy",
        95.. => "thunderstorm",
        _ => "rainy",
    }
}
pub fn condition(code: i64) -> &'static str {
    match code {
        ..=0 => "Clear",
        1 => "Mostly Clear",
        2 => "Partly Cloudy",
        3 => "Cloudy",
        ..=48 => "Fog",
        ..=57 => "Drizzle",
        71..=77 | 85 | 86 => "Snow",
        95.. => "Thunderstorm",
        80.. => "Showers",
        _ => "Rain",
    }
}
