//! The built-in device layouts (the same JSON the window draws) and the lookup from a MIDI note
//! to "which device, which control". Mirrors src/js/devices.js.

use std::collections::HashMap;

use serde::Deserialize;

use crate::config::Instance;

#[derive(Debug, Deserialize)]
pub struct Match {
    /// Matches any port whose name contains this (case-insensitive).
    pub port: String,
    /// Also matches ports whose whole name is one of these (case-insensitive), e.g. the Windows name.
    #[serde(default, rename = "portExact")]
    pub port_exact: Vec<String>,
    pub channel: Option<u8>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Control {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub inactive: bool,
    pub note: Option<i32>,
    pub note_cw: Option<i32>,
    pub note_ccw: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct Layout {
    pub id: String,
    #[serde(rename = "match")]
    pub matcher: Match,
    pub controls: Vec<Control>,
}

/// Matches an exact port name, also allowing Windows' numeric duplicate prefix (e.g. `"2- SMC-PAD Pocket"`).
fn matches_port_exact(lower_name: &str, exact: &str) -> bool {
    let target = exact.to_lowercase();
    if lower_name == target {
        return true;
    }
    if let Some(prefix) = lower_name.strip_suffix(&target)
        && let Some(digits) = prefix.strip_suffix("- ")
    {
        return !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

impl Layout {
    pub fn port_matches(&self, port_name: &str) -> bool {
        let name = port_name.to_lowercase();
        name.contains(&self.matcher.port.to_lowercase())
            || self
                .matcher
                .port_exact
                .iter()
                .any(|p| matches_port_exact(&name, p))
    }
}

const BUILT_IN: &[&str] = &[
    include_str!("../../src/layouts/fm1.json"),
    include_str!("../../src/layouts/smc-pad-pocket.json"),
];

pub fn built_in() -> Vec<Layout> {
    BUILT_IN
        .iter()
        .map(|json| {
            serde_json::from_str(json).expect("built-in layout JSON is valid (checked by tests)")
        })
        .collect()
}

pub fn is_known_layout(id: &str) -> bool {
    built_in().iter().any(|l| l.id == id)
}

/// A control that received input. `key` is the binding key without the instance:
/// the control id, or `<id>:cw` / `<id>:ccw` for knob directions.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub instance: String,
    pub key: String,
    /// Knobs only send note-on, so they cannot be held or long-pressed.
    pub is_knob: bool,
}

impl Hit {
    pub fn binding_key(&self) -> String {
        format!("{}/{}", self.instance, self.key)
    }
}

/// For each instance (in order): layout position and note -> (control key, is_knob).
type IndexEntry = (Instance, usize, HashMap<i32, (String, bool)>);

/// Note lookup for the current set of devices.
pub struct Index {
    layouts: Vec<Layout>,
    entries: Vec<IndexEntry>,
}

impl Index {
    pub fn new(layouts: Vec<Layout>, instances: &[Instance]) -> Self {
        let mut entries = Vec::new();
        for inst in instances {
            let Some(li) = layouts.iter().position(|l| l.id == inst.layout) else {
                continue;
            };
            let mut notes = HashMap::new();
            for c in layouts[li].controls.iter().filter(|c| !c.inactive) {
                if c.kind == "knob" {
                    if let (Some(cw), Some(ccw)) = (c.note_cw, c.note_ccw) {
                        if let Some(n) = cw.checked_add(inst.shift) {
                            notes.insert(n, (format!("{}:cw", c.id), true));
                        }
                        if let Some(n) = ccw.checked_add(inst.shift) {
                            notes.insert(n, (format!("{}:ccw", c.id), true));
                        }
                    }
                } else if let Some(n) = c.note.and_then(|n| n.checked_add(inst.shift)) {
                    notes.insert(n, (c.id.clone(), false));
                }
            }
            entries.push((inst.clone(), li, notes));
        }
        Index { layouts, entries }
    }

    pub fn find(&self, port_name: &str, channel: u8, note: u8) -> Option<Hit> {
        for (inst, li, notes) in &self.entries {
            let layout = &self.layouts[*li];
            if !layout.port_matches(port_name) {
                continue;
            }
            let want = inst.channel.or(layout.matcher.channel);
            if want.is_some_and(|w| w != channel) {
                continue;
            }
            if let Some((key, is_knob)) = notes.get(&(note as i32)) {
                return Some(Hit {
                    instance: inst.id.clone(),
                    key: key.clone(),
                    is_knob: *is_knob,
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn finds_fm1_and_both_smc_pads() {
        let mut devices = Config::default().devices;
        devices.push(Instance {
            id: "smc-1".into(),
            layout: "smc-pad-pocket".into(),
            name: "SMC-PAD Pocket 1".into(),
            shift: 0,
            channel: None,
        });
        devices.push(Instance {
            id: "smc-2".into(),
            layout: "smc-pad-pocket".into(),
            name: "2".into(),
            shift: 16,
            channel: None,
        });
        let idx = Index::new(built_in(), &devices);
        assert_eq!(idx.find("FM-1", 1, 41).unwrap().binding_key(), "fm1/btn.FX");
        let knob = idx.find("FM-1", 1, 97).unwrap();
        assert_eq!(
            (knob.binding_key().as_str(), knob.is_knob),
            ("fm1/knob.KNOB1:ccw", true)
        );
        let port = "SINCO SMC-PAD Pocket-Master";
        assert_eq!(idx.find(port, 10, 36).unwrap().binding_key(), "smc-1/pad.1");
        assert_eq!(idx.find(port, 10, 55).unwrap().binding_key(), "smc-2/pad.4");
        assert_eq!(idx.find("SINCO SMC-PAD Pocket-Private", 10, 36), None);
        // Windows port names: only the plain one (or `"2- "` numbered duplicate) carries the pads.
        assert_eq!(
            idx.find("SMC-PAD Pocket", 10, 36).unwrap().binding_key(),
            "smc-1/pad.1"
        );
        assert_eq!(
            idx.find("2- SMC-PAD Pocket", 10, 36).unwrap().binding_key(),
            "smc-1/pad.1"
        );
        assert_eq!(idx.find("MIDIIN2 (SMC-PAD Pocket)", 10, 36), None);
        assert_eq!(idx.find("MIDIIN3 (SMC-PAD Pocket)", 10, 36), None);
        assert_eq!(idx.find("FM-1", 2, 41), None);
        assert_eq!(idx.find("T16+3", 1, 41), None);
    }
}
