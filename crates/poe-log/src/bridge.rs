//! State file written by the ExileApi plugin `CampaignOverlayBridge`
//! (`%LOCALAPPDATA%\PoECampaignOverlay\exileapi-state.txt`, `key=value` lines).

use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeState {
    pub in_game: bool,
    /// increments on every zone-in (also when re-entering the same area)
    pub zone_seq: u64,
    pub area_id: String,
    pub area_level: u32,
    pub is_town: bool,
    pub level: u32,
    pub name: String,
}

pub fn parse_bridge(text: &str) -> BridgeState {
    let mut s = BridgeState::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "in_game" => s.in_game = v == "1",
            "zone_seq" => s.zone_seq = v.parse().unwrap_or(0),
            "area_id" => s.area_id = v.to_string(),
            "area_level" => s.area_level = v.parse().unwrap_or(0),
            "is_town" => s.is_town = v == "1",
            "level" => s.level = v.parse().unwrap_or(0),
            "name" => s.name = v.to_string(),
            _ => {}
        }
    }
    s
}

/// What changed between two bridge snapshots.
#[derive(Debug, PartialEq, Eq)]
pub enum BridgeChange {
    Area { area_id: String, area_level: u32 },
    Level { name: String, level: u32 },
}

pub fn diff_bridge(old: Option<&BridgeState>, new: &BridgeState) -> Vec<BridgeChange> {
    let mut out = Vec::new();
    if !new.in_game {
        return out;
    }
    let zone_changed = match old {
        None => true,
        Some(o) => !o.in_game || o.zone_seq != new.zone_seq || o.area_id != new.area_id,
    };
    if zone_changed && !new.area_id.is_empty() {
        out.push(BridgeChange::Area { area_id: new.area_id.clone(), area_level: new.area_level });
    }
    let level_changed = match old {
        None => true,
        Some(o) => o.level != new.level || o.name != new.name,
    };
    if level_changed && new.level > 0 && new.level <= 100 {
        out.push(BridgeChange::Level { name: new.name.clone(), level: new.level });
    }
    out
}

/// Default location of the state file.
pub fn default_bridge_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("PoECampaignOverlay").join("exileapi-state.txt"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "version=1\nin_game=1\nzone_seq=4\narea_id=1_1_2\narea_name=The Coast\nact=1\nis_town=0\narea_level=2\nlevel=3\nname=ExileHero\n";

    #[test]
    fn parses_state() {
        let s = parse_bridge(SAMPLE);
        assert!(s.in_game);
        assert_eq!(s.zone_seq, 4);
        assert_eq!(s.area_id, "1_1_2");
        assert_eq!(s.area_level, 2);
        assert_eq!(s.level, 3);
        assert_eq!(s.name, "ExileHero");
    }

    #[test]
    fn handles_crlf_and_garbage() {
        let s = parse_bridge("in_game=1\r\narea_id=1_1_town\r\nnonsense\r\nlevel=abc\r\n");
        assert_eq!(s.area_id, "1_1_town");
        assert_eq!(s.level, 0);
    }

    #[test]
    fn diff_reports_first_state_then_only_changes() {
        let a = parse_bridge(SAMPLE);
        assert_eq!(diff_bridge(None, &a).len(), 2);
        assert!(diff_bridge(Some(&a), &a).is_empty());

        let mut re_entry = a.clone();
        re_entry.zone_seq = 5; // same area id, new instance
        assert_eq!(
            diff_bridge(Some(&a), &re_entry),
            vec![BridgeChange::Area { area_id: "1_1_2".into(), area_level: 2 }]
        );

        let mut lvl = a.clone();
        lvl.level = 4;
        assert_eq!(
            diff_bridge(Some(&a), &lvl),
            vec![BridgeChange::Level { name: "ExileHero".into(), level: 4 }]
        );
    }

    #[test]
    fn diff_ignores_menus_and_loading() {
        let a = parse_bridge(SAMPLE);
        let menu = parse_bridge("in_game=0\n");
        assert!(diff_bridge(Some(&a), &menu).is_empty());
        // back in game after the menu: report the zone again
        assert_eq!(diff_bridge(Some(&menu), &a).len(), 2);
        let mut loading = a.clone();
        loading.zone_seq = 9;
        loading.area_id.clear();
        assert_eq!(diff_bridge(Some(&a), &loading), vec![]);
    }
}
