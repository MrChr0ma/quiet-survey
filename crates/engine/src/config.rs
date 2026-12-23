//! Balancing values, read from `balance.toml`.
//!
//! The file is embedded in the program with `include_str!`, so the web build
//! works without reading anything from a disk.

use serde::Deserialize;

const BALANCE_TOML: &str = include_str!("../balance.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct Balance {
    pub limits: Limits,
    pub soc: Soc,
    pub hint: HintCost,
    pub modules: ModuleValues,
    costs: CostTable,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Limits {
    pub minutes: u32,
    pub detection: f32,
    pub alert_at: f32,
    pub hunt_at: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Soc {
    pub alert_factor: f32,
    pub hunt_factor: f32,
    pub hunt_minutes_per_point: u32,
    pub erased_logs: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModuleValues {
    pub ghost_scan_factor: f32,
    pub quick_crack_minutes: u32,
    pub deep_clean_factor: f32,
    pub patience_minutes_per_point: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HintCost {
    pub first_minutes: u32,
    pub second_minutes: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
pub struct Cost {
    pub minutes: u32,
    pub detection: f32,
    /// Extra share of the detection for each earlier use.
    #[serde(default)]
    pub repeat: f32,
}

#[derive(Debug, Clone, Deserialize)]
struct CostTable {
    scan_fast: Cost,
    scan_slow: Cost,
    sweep_fast: Cost,
    sweep_slow: Cost,
    web_request: Cost,
    web_attack: Cost,
    login: Cost,
    login_failed: Cost,
    wide_search: Cost,
    privileged_run: Cost,
    privilege_change: Cost,
    crack: Cost,
    honeypot: Cost,
    name_query: Cost,
    key_scan: Cost,
    knock: Cost,
}

/// The kinds of action that cost something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Noise {
    ScanFast,
    ScanSlow,
    SweepFast,
    SweepSlow,
    WebRequest,
    WebAttack,
    Login,
    LoginFailed,
    WideSearch,
    PrivilegedRun,
    PrivilegeChange,
    Crack,
    Honeypot,
    NameQuery,
    KeyScan,
    Knock,
}

impl Balance {
    /// Reads the embedded file. It is part of the source code, so a mistake in
    /// it is a programming error: stopping at once with a clear message is right.
    pub fn load() -> Self {
        match toml::from_str(BALANCE_TOML) {
            Ok(balance) => balance,
            Err(error) => panic!("balance.toml is invalid: {error}"),
        }
    }

    pub fn cost(&self, noise: Noise) -> Cost {
        match noise {
            Noise::ScanFast => self.costs.scan_fast,
            Noise::ScanSlow => self.costs.scan_slow,
            Noise::SweepFast => self.costs.sweep_fast,
            Noise::SweepSlow => self.costs.sweep_slow,
            Noise::WebRequest => self.costs.web_request,
            Noise::WebAttack => self.costs.web_attack,
            Noise::Login => self.costs.login,
            Noise::LoginFailed => self.costs.login_failed,
            Noise::WideSearch => self.costs.wide_search,
            Noise::PrivilegedRun => self.costs.privileged_run,
            Noise::PrivilegeChange => self.costs.privilege_change,
            Noise::Crack => self.costs.crack,
            Noise::Honeypot => self.costs.honeypot,
            Noise::NameQuery => self.costs.name_query,
            Noise::KeyScan => self.costs.key_scan,
            Noise::Knock => self.costs.knock,
        }
    }
}
