//! Device registry and conservative protocol capabilities.
//! SPDX-License-Identifier: GPL-3.0-only
//! IDs and mode flags cross-referenced with ptouch-print libptouch.c,
//! revision 41c4af0d0dae2310b4d4cee74b3c427d8144e897 (see NOTICE).
use serde_json::{json, Value};

pub const VID: u16 = 0x04f9;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterMode {
    Legacy,
    PackBitsModern,
}
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub pid: u16,
    pub name: &'static str,
    pub mode: RasterMode,
    pub precut: bool,
    pub tested: bool,
}
// All enabled profiles share the existing 180 dpi, 128-dot renderer.
// A new resolution or head geometry requires a separate renderer profile.
pub const PROFILES: &[Profile] = &[
    Profile {
        pid: 0x202d,
        name: "PT-2430PC",
        mode: RasterMode::Legacy,
        precut: true,
        tested: true,
    },
    Profile {
        pid: 0x201f,
        name: "PT-2700",
        mode: RasterMode::Legacy,
        precut: true,
        tested: false,
    },
    Profile {
        pid: 0x2041,
        name: "PT-2730",
        mode: RasterMode::Legacy,
        precut: false,
        tested: false,
    },
    Profile {
        pid: 0x2061,
        name: "PT-P700",
        mode: RasterMode::PackBitsModern,
        precut: true,
        tested: false,
    },
    Profile {
        pid: 0x2062,
        name: "PT-P750W",
        mode: RasterMode::PackBitsModern,
        precut: false,
        tested: false,
    },
];
pub fn profile(pid: u16) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.pid == pid)
}
pub fn experimental_enabled() -> bool {
    matches!(std::env::var("DRUCKWERK_EXPERIMENTAL").as_deref(), Ok("1"))
}
pub fn lite(pid: u16) -> bool {
    matches!(pid, 0x2030 | 0x2031 | 0x2064 | 0x2065)
}
pub fn name(pid: u16) -> &'static str {
    if let Some(p) = profile(pid) {
        return p.name;
    }
    match pid {
        0x2030 => "PT-1230PC (Editor Lite)",
        0x2031 => "PT-2430PC (Editor Lite)",
        0x2064 => "PT-P700 (Editor Lite)",
        0x2065 => "PT-P750W (Editor Lite)",
        0x202c => "PT-1230PC",
        0x2007 => "PT-2420PC",
        0x2011 => "PT-2450PC",
        0x2004 => "PT-2300",
        0x2019 => "PT-1950",
        0x205e => "PT-H500",
        0x205f => "PT-E500",
        0x2060 => "PT-E550W",
        0x2073 => "PT-D450",
        0x2074 => "PT-D600",
        0x20af => "PT-P710BT",
        0x20df => "PT-D410",
        0x20e0 => "PT-D460BT",
        0x20e1 => "PT-D610BT",
        0x2201 => "PT-E310BT",
        0x2203 => "PT-E560BT",
        0x203c => "PT-9700PC",
        0x2085 => "PT-P900Wc",
        _ => "Unrecognized Brother USB device",
    }
}
impl Profile {
    pub fn json(&self) -> Value {
        json!({"model":self.name,"usb_id":format!("04f9:{:04x}",self.pid),
            "support":if self.tested {"hardware-tested"} else {"experimental"},
            "dpi":180,"head_dots":128,"precut_supported":self.precut,
            "max_copies":if self.tested {20} else {1},
            "print_enabled":self.tested || experimental_enabled()})
    }
}
pub fn catalog() -> Value {
    json!(PROFILES.iter().map(Profile::json).collect::<Vec<_>>())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_is_unique_and_conservative() {
        for p in PROFILES {
            assert_eq!(PROFILES.iter().filter(|q| q.pid == p.pid).count(), 1);
            assert!(!lite(p.pid));
        }
        assert_eq!(profile(0x202d).unwrap().mode, RasterMode::Legacy);
        assert!(profile(0x202d).unwrap().tested);
        assert_eq!(profile(0x2061).unwrap().mode, RasterMode::PackBitsModern);
        assert!(!profile(0x2061).unwrap().tested);
        assert!(profile(0x202c).is_none()); // manual cutter and different usable head geometry
        assert!(profile(0x20e1).is_none()); // different page information / chaining
        assert!(profile(0xffff).is_none());
    }
}
