//! Preset resolution, application, active-preset detection, cycling and rules.
//! Pure logic over a device snapshot, so it is unit tested without hardware.

use crate::audio::{AudioBackend, Defaults, DevState, Device, Flow, Role};
use crate::config::{Config, DeviceRef, Preset, Rule, RuleEvent, Slot, SlotKind, SlotMode};
use std::collections::HashMap;

/// Finds the device a reference points to: by endpoint id first, then by exact name
/// (endpoint ids can change when a driver is reinstalled).
pub fn find_ref<'a>(r: &DeviceRef, flow: Flow, devices: &'a [Device]) -> Option<&'a Device> {
    if let Some(d) = devices.iter().find(|d| d.id == r.id && d.flow == flow) {
        return Some(d);
    }
    let same_name = || devices.iter().filter(|d| d.flow == flow && !r.name.is_empty() && d.name == r.name);
    same_name().find(|d| d.active()).or_else(|| same_name().next())
}

/// The first connected device in a slot's list, with its position in the list.
pub fn resolve<'a>(slot: &Slot, flow: Flow, devices: &'a [Device]) -> Option<(usize, &'a Device)> {
    if slot.mode != SlotMode::Devices {
        return None;
    }
    slot.devices.iter().enumerate().find_map(|(i, r)| find_ref(r, flow, devices).filter(|d| d.active()).map(|d| (i, d)))
}

/// Which device each role should end up on, or None to leave it alone.
fn targets<'a>(preset: &'a Preset, devices: &'a [Device], defaults: &'a Defaults) -> HashMap<SlotKind, Target<'a>> {
    let mut out = HashMap::new();
    for kind in SlotKind::ALL {
        let slot = preset.slot(kind);
        let t = match slot.mode {
            SlotMode::Unchanged => Target::Unchanged,
            SlotMode::Devices => match resolve(slot, kind.flow(), devices) {
                Some((i, d)) => Target::Device { id: &d.id, name: &d.name, index: i },
                None => Target::Missing,
            },
            SlotMode::SameAsDefault if kind.is_comm() => {
                let main = preset.slot(kind.main());
                match (main.mode, resolve(main, kind.flow(), devices)) {
                    (SlotMode::Devices, Some((_, d))) => Target::Follow { id: Some(&d.id) },
                    (SlotMode::Devices, None) => Target::Unchanged,
                    _ => Target::Follow { id: defaults.get(kind.flow(), Role::Default) },
                }
            }
            SlotMode::SameAsDefault => Target::Unchanged,
        };
        out.insert(kind, t);
    }
    out
}

#[derive(Clone, Copy, Debug)]
enum Target<'a> {
    Unchanged,
    Missing,
    Device { id: &'a str, name: &'a str, index: usize },
    Follow { id: Option<&'a str> },
}

fn role_of(kind: SlotKind) -> Role {
    if kind.is_comm() { Role::Communications } else { Role::Default }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ApplyReport {
    pub preset_id: String,
    pub preset_name: String,
    pub output: Option<String>,
    pub input: Option<String>,
    /// Human-readable notes such as "Headset not connected, using Speakers".
    pub fallbacks: Vec<String>,
    pub missing: Vec<SlotKind>,
    pub errors: Vec<String>,
    pub changed_output: bool,
    pub elapsed_ms: f64,
}

/// Applies a preset: default devices first (output, input, communications), then volumes.
/// Roles already on the right device are skipped.
pub fn apply(backend: &dyn AudioBackend, preset: &Preset, devices: &[Device], defaults: &Defaults) -> ApplyReport {
    let start = std::time::Instant::now();
    let mut rep = ApplyReport { preset_id: preset.id.clone(), preset_name: preset.name.clone(), ..Default::default() };
    let t = targets(preset, devices, defaults);

    for kind in SlotKind::ALL {
        let (id, name) = match t[&kind] {
            Target::Unchanged => continue,
            Target::Missing => {
                rep.missing.push(kind);
                continue;
            }
            Target::Device { id, name, index } => {
                if index > 0 {
                    let wanted = &preset.slot(kind).devices[0].name;
                    rep.fallbacks.push(format!("{wanted} not connected, using {name}"));
                }
                (id, name)
            }
            Target::Follow { id: Some(id) } => (id, ""),
            Target::Follow { id: None } => continue,
        };
        match kind {
            SlotKind::Output => rep.output = Some(name.to_string()),
            SlotKind::Input => rep.input = Some(name.to_string()),
            _ => {}
        }
        let role = role_of(kind);
        if defaults.get(kind.flow(), role) == Some(id) {
            continue;
        }
        if kind == SlotKind::Output {
            rep.changed_output = true;
        }
        if let Err(e) = backend.set_default(id, kind.flow(), role) {
            rep.errors.push(format!("{}: {e}", kind.label()));
        }
    }

    for kind in SlotKind::ALL {
        let slot = preset.slot(kind);
        if slot.mode != SlotMode::Devices {
            continue;
        }
        let Target::Device { id, .. } = t[&kind] else { continue };
        if let Some(v) = slot.volume
            && let Err(e) = backend.set_volume(id, v)
        {
            rep.errors.push(format!("{} volume: {e}", kind.label()));
        }
        if let Some(m) = slot.mute
            && let Err(e) = backend.set_mute(id, m)
        {
            rep.errors.push(format!("{} mute: {e}", kind.label()));
        }
    }
    rep.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    rep
}

/// True when the current defaults are what applying the preset would produce.
pub fn matches(preset: &Preset, devices: &[Device], defaults: &Defaults) -> bool {
    let t = targets(preset, devices, defaults);
    let mut any = false;
    for kind in SlotKind::ALL {
        let current = defaults.get(kind.flow(), role_of(kind));
        match t[&kind] {
            Target::Unchanged => {}
            Target::Missing => return false,
            Target::Device { id, .. } | Target::Follow { id: Some(id) } => {
                if current != Some(id) {
                    return false;
                }
                any |= matches!(t[&kind], Target::Device { .. });
            }
            Target::Follow { id: None } => {}
        }
    }
    any
}

/// The preset matching the current defaults; the last applied one wins ties.
pub fn active_preset(config: &Config, devices: &[Device], defaults: &Defaults, last: Option<&str>) -> Option<String> {
    if let Some(p) = last.and_then(|id| config.preset(id))
        && matches(p, devices, defaults)
    {
        return Some(p.id.clone());
    }
    config.presets.iter().find(|p| matches(p, devices, defaults)).map(|p| p.id.clone())
}

/// A preset can be applied if at least one of its device lists has a connected device.
pub fn available(preset: &Preset, devices: &[Device]) -> bool {
    SlotKind::ALL.iter().any(|&k| resolve(preset.slot(k), k.flow(), devices).is_some())
}

/// The next (dir = 1) or previous (dir = -1) preset in the cycle.
pub fn cycle(config: &Config, devices: &[Device], active: Option<&str>, dir: i32) -> Option<String> {
    let list: Vec<&Preset> = config.presets.iter().filter(|p| p.in_cycle && available(p, devices)).collect();
    if list.is_empty() {
        return None;
    }
    let n = list.len() as i32;
    let next = match active.and_then(|a| list.iter().position(|p| p.id == a)) {
        Some(pos) => (pos as i32 + dir).rem_euclid(n),
        None if dir >= 0 => 0,
        None => n - 1,
    };
    Some(list[next as usize].id.clone())
}

/// Device connection state keyed by endpoint id, used to detect connects and disconnects.
pub type StateMap = HashMap<String, bool>;

pub fn state_map(devices: &[Device]) -> StateMap {
    devices.iter().map(|d| (d.id.clone(), d.state == DevState::Active)).collect()
}

/// The rule to run after a device change. When several match, the lowest in the list wins.
pub fn rule_to_fire<'a>(rules: &'a [Rule], prev: &StateMap, devices: &[Device]) -> Option<&'a Rule> {
    let mut fired = None;
    for rule in rules.iter().filter(|r| r.enabled && !r.preset.is_empty()) {
        let dev =
            find_ref(&rule.device, Flow::Output, devices).or_else(|| find_ref(&rule.device, Flow::Input, devices));
        let id = dev.map(|d| d.id.as_str()).unwrap_or(&rule.device.id);
        let was = prev.get(id).copied().unwrap_or(false);
        let now = dev.is_some_and(|d| d.active());
        let hit = match rule.event {
            RuleEvent::Connected => now && !was,
            RuleEvent::Disconnected => was && !now,
        };
        if hit {
            fired = Some(rule);
        }
    }
    fired
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        calls: RefCell<Vec<String>>,
    }

    impl AudioBackend for Fake {
        fn set_default(&self, id: &str, _flow: Flow, role: Role) -> Result<(), String> {
            self.calls.borrow_mut().push(format!("default {id} {role:?}"));
            Ok(())
        }
        fn set_volume(&self, id: &str, v: f32) -> Result<(), String> {
            self.calls.borrow_mut().push(format!("volume {id} {v}"));
            Ok(())
        }
        fn set_mute(&self, id: &str, m: bool) -> Result<(), String> {
            self.calls.borrow_mut().push(format!("mute {id} {m}"));
            Ok(())
        }
    }

    fn dev(id: &str, flow: Flow, state: DevState) -> Device {
        Device {
            id: id.into(),
            name: format!("{id} name"),
            adapter: String::new(),
            flow,
            state,
            volume: Some(0.5),
            muted: Some(false),
        }
    }

    fn r(id: &str) -> DeviceRef {
        DeviceRef { id: id.into(), name: format!("{id} name") }
    }

    fn slot(ids: &[&str]) -> Slot {
        Slot { mode: SlotMode::Devices, devices: ids.iter().map(|i| r(i)).collect(), ..Default::default() }
    }

    fn devices() -> Vec<Device> {
        vec![
            dev("bt", Flow::Output, DevState::Unplugged),
            dev("usb", Flow::Output, DevState::Active),
            dev("spk", Flow::Output, DevState::Active),
            dev("mic", Flow::Input, DevState::Active),
            dev("cam", Flow::Input, DevState::Active),
        ]
    }

    fn preset(name: &str, out: &[&str], inp: &[&str]) -> Preset {
        Preset { id: name.into(), name: name.into(), output: slot(out), input: slot(inp), ..Default::default() }
    }

    #[test]
    fn uses_first_connected_fallback() {
        let p = preset("g", &["bt", "usb", "spk"], &["mic"]);
        let fake = Fake::default();
        let rep = apply(&fake, &p, &devices(), &Defaults::default());
        assert_eq!(rep.output.as_deref(), Some("usb name"));
        assert_eq!(rep.fallbacks, vec!["bt name not connected, using usb name"]);
        let calls = fake.calls.borrow();
        assert!(calls.contains(&"default usb Default".to_string()));
        assert!(calls.contains(&"default usb Communications".to_string()), "comms follows default: {calls:?}");
        assert!(calls.contains(&"default mic Default".to_string()));
    }

    #[test]
    fn missing_everything_reports_missing() {
        let p = preset("g", &["bt"], &[]);
        let fake = Fake::default();
        let rep = apply(&fake, &p, &devices(), &Defaults::default());
        assert_eq!(rep.missing, vec![SlotKind::Output, SlotKind::Input]);
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn second_apply_changes_nothing_and_matches() {
        let mut p = preset("g", &["spk"], &["mic"]);
        p.output.volume = Some(0.4);
        let defaults = Defaults {
            output: Some("spk".into()),
            input: Some("mic".into()),
            comm_output: Some("spk".into()),
            comm_input: Some("mic".into()),
        };
        let fake = Fake::default();
        let rep = apply(&fake, &p, &devices(), &defaults);
        assert!(!rep.changed_output);
        assert_eq!(*fake.calls.borrow(), vec!["volume spk 0.4".to_string()]);
        assert!(matches(&p, &devices(), &defaults));
        let other = Defaults { comm_output: Some("usb".into()), ..defaults };
        assert!(!matches(&p, &devices(), &other));
    }

    #[test]
    fn name_match_when_id_changed() {
        let p = Preset {
            output: Slot {
                mode: SlotMode::Devices,
                devices: vec![DeviceRef { id: "old".into(), name: "spk name".into() }],
                ..Default::default()
            },
            ..Default::default()
        };
        let devs = devices();
        let (_, d) = resolve(&p.output, Flow::Output, &devs).unwrap();
        assert_eq!(d.id, "spk");
    }

    #[test]
    fn cycling_skips_unavailable_and_wraps() {
        let cfg = Config {
            presets: vec![preset("a", &["spk"], &[]), preset("b", &["bt"], &[]), preset("c", &["usb"], &[])],
            ..Default::default()
        };
        let d = devices();
        assert_eq!(cycle(&cfg, &d, Some("a"), 1).as_deref(), Some("c"));
        assert_eq!(cycle(&cfg, &d, Some("c"), 1).as_deref(), Some("a"));
        assert_eq!(cycle(&cfg, &d, Some("a"), -1).as_deref(), Some("c"));
        assert_eq!(cycle(&cfg, &d, None, 1).as_deref(), Some("a"));
    }

    #[test]
    fn rules_fire_on_connect_and_disconnect() {
        let rules = vec![
            Rule { device: r("bt"), event: RuleEvent::Connected, preset: "headset".into(), ..Default::default() },
            Rule { device: r("bt"), event: RuleEvent::Disconnected, preset: "speakers".into(), ..Default::default() },
        ];
        let before = devices();
        let prev = state_map(&before);
        let mut after = before.clone();
        after[0].state = DevState::Active;
        assert_eq!(rule_to_fire(&rules, &prev, &after).unwrap().preset, "headset");
        let prev2 = state_map(&after);
        assert_eq!(rule_to_fire(&rules, &prev2, &before).unwrap().preset, "speakers");
        assert!(rule_to_fire(&rules, &prev, &before).is_none());
    }
}
