//! Read-only helpers for Path of Exile's `Client.txt` log.
//!
//! The game writes a plain text log. We only *read* it, the same way
//! trade/leveling tools do. No game memory, no input automation.
//! `bridge` only parses a text file written by an optional ExileApi plugin.

pub mod bridge;

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEvent {
    /// `Generating level 13 area "1_2_1" with seed ...`
    /// Area ids are internal and identical for every client language.
    AreaGenerated { area_level: u32, area_id: String },
    /// `: Name (Ranger) is now level 15` (and localized variants)
    LevelUp { name: String, class: String, level: u32 },
}

/// Parse one log line. Returns `None` for lines we don't care about.
pub fn parse_line(line: &str) -> Option<LogEvent> {
    parse_area(line).or_else(|| parse_level_up(line))
}

/// `2026/11/18 18:14:31 ...` → `"18:14:31"` (game's local clock), if present.
pub fn line_time(line: &str) -> Option<&str> {
    let b = line.as_bytes();
    if b.len() >= 19 && b[4] == b'/' && b[7] == b'/' && b[10] == b' ' && b[13] == b':' && b[16] == b':' {
        line.get(11..19)
    } else {
        None
    }
}

fn parse_area(line: &str) -> Option<LogEvent> {
    const KEY: &str = "Generating level ";
    let start = line.find(KEY)? + KEY.len();
    let rest = &line[start..];
    let digits_end = rest.find(|c: char| !c.is_ascii_digit())?;
    let area_level: u32 = rest[..digits_end].parse().ok()?;
    let rest = &rest[digits_end..];
    const AREA: &str = " area \"";
    let id_start = rest.find(AREA)? + AREA.len();
    let rest = &rest[id_start..];
    let id_end = rest.find('"')?;
    let area_id = rest[..id_end].to_string();
    if area_id.is_empty() {
        return None;
    }
    Some(LogEvent::AreaGenerated { area_level, area_id })
}

fn parse_level_up(line: &str) -> Option<LogEvent> {
    // Only system messages: "... [INFO Client 123] : Name (Class) ..."
    let lower = line.to_lowercase();
    let is_english = line.contains(") is now level ");
    let is_localized = lower.contains("уров") || lower.contains("niveau") || lower.contains("nível") || lower.contains("stufe");
    if !is_english && !is_localized {
        return None;
    }
    let colon = line.find("] : ")? + 4;
    let msg = &line[colon..];
    let open = msg.find(" (")?;
    let close = msg[open..].find(')')? + open;
    let name = msg[..open].trim().to_string();
    let class = msg[open + 2..close].trim().to_string();
    if name.is_empty() || name.contains(' ') || class.is_empty() {
        return None;
    }
    // level = last number in the message tail
    let tail = &msg[close + 1..];
    let mut level = None;
    let mut cur = String::new();
    for c in tail.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            cur.push(c);
        } else if !cur.is_empty() {
            level = cur.parse::<u32>().ok();
            cur.clear();
        }
    }
    let level = level?;
    if level == 0 || level > 100 {
        return None;
    }
    Some(LogEvent::LevelUp { name, class, level })
}

/// Follows a growing text file, like `tail -f`.
///
/// The file stays open and every poll simply reads until EOF. We deliberately do
/// not trust the file size from directory metadata: on Windows it can lag behind
/// while another process (the game) keeps the file open for writing.
pub struct Tailer {
    path: PathBuf,
    file: Option<File>,
    pos: u64,
    partial: Vec<u8>,
}

impl Tailer {
    /// Open the file and position `backfill` bytes before its end
    /// (so the caller can learn the current zone/level on startup).
    pub fn open(path: impl AsRef<Path>, backfill: u64) -> io::Result<(Self, Vec<String>)> {
        let path = path.as_ref().to_path_buf();
        let mut f = File::open(&path)?;
        let len = f.seek(SeekFrom::End(0))?;
        let start = len.saturating_sub(backfill);
        f.seek(SeekFrom::Start(start))?;
        let mut t = Tailer { path, file: Some(f), pos: start, partial: Vec::new() };
        let mut lines = t.poll()?;
        if start > 0 && !lines.is_empty() {
            lines.remove(0); // first line is probably cut in half
        }
        Ok((t, lines))
    }

    /// Return complete new lines written since the last call.
    pub fn poll(&mut self) -> io::Result<Vec<String>> {
        let mut file = match self.file.take() {
            Some(f) => f,
            None => {
                let mut f = File::open(&self.path)?;
                f.seek(SeekFrom::Start(self.pos))?;
                f
            }
        };
        let mut buf = Vec::new();
        // on error the handle is dropped and reopened on the next poll
        file.read_to_end(&mut buf)?;
        self.file = Some(file);
        if buf.is_empty() {
            // Nothing new: check whether the file was truncated or recreated.
            match std::fs::metadata(&self.path) {
                Ok(m) if m.len() < self.pos => {
                    self.pos = 0;
                    self.partial.clear();
                    self.file = None;
                    return self.poll();
                }
                Ok(_) => {}
                Err(e) => {
                    self.file = None;
                    return Err(e);
                }
            }
            return Ok(Vec::new());
        }
        self.pos += buf.len() as u64;
        self.partial.extend_from_slice(&buf);
        let mut out = Vec::new();
        while let Some(nl) = self.partial.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.partial.drain(..=nl).collect();
            let s = String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string();
            if !s.is_empty() {
                out.push(s);
            }
        }
        Ok(out)
    }
}

/// Likely locations of Client.txt on Windows (Steam libraries + standalone).
pub fn candidate_log_paths() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let steam_dirs = [
        r"C:\Program Files (x86)\Steam",
        r"C:\Program Files\Steam",
        r"D:\Steam",
        r"D:\Program Files (x86)\Steam",
    ];
    for steam in steam_dirs {
        let vdf = Path::new(steam).join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = std::fs::read_to_string(&vdf) {
            for lib in parse_library_folders(&text) {
                roots.push(lib.join("steamapps").join("common").join("Path of Exile"));
            }
        }
        roots.push(Path::new(steam).join("steamapps").join("common").join("Path of Exile"));
    }
    for drive in ['C', 'D', 'E', 'F', 'G'] {
        roots.push(PathBuf::from(format!(r"{drive}:\SteamLibrary\steamapps\common\Path of Exile")));
        roots.push(PathBuf::from(format!(r"{drive}:\Games\Path of Exile")));
    }
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Grinding Gear Games\Path of Exile"));
    roots.push(PathBuf::from(r"C:\Program Files\Grinding Gear Games\Path of Exile"));

    let mut out: Vec<PathBuf> = Vec::new();
    for r in roots {
        let p = r.join("logs").join("Client.txt");
        if p.is_file() && !out.iter().any(|o| o == &p) {
            out.push(p);
        }
    }
    // most recently written first = the game you actually play
    out.sort_by_key(|p| std::cmp::Reverse(std::fs::metadata(p).and_then(|m| m.modified()).ok()));
    out
}

/// Extract `"path"  "D:\\SteamLibrary"` entries from Steam's libraryfolders.vdf.
pub fn parse_library_folders(vdf: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("\"path\"") {
            let v = rest.trim().trim_matches('"').replace("\\\\", "\\");
            if !v.is_empty() {
                out.push(PathBuf::from(v));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn parses_area_line() {
        let l = r#"2026/11/18 18:00:00 123 cff945b9 [DEBUG Client 1234] Generating level 13 area "1_2_1" with seed 2766040497"#;
        assert_eq!(
            parse_line(l),
            Some(LogEvent::AreaGenerated { area_level: 13, area_id: "1_2_1".into() })
        );
    }

    #[test]
    fn parses_town_and_map_ids() {
        let l = r#"[DEBUG Client 1] Generating level 1 area "1_1_town" with seed 1"#;
        assert!(matches!(parse_line(l), Some(LogEvent::AreaGenerated { area_level: 1, ref area_id }) if area_id == "1_1_town"));
    }

    #[test]
    fn parses_english_level_up() {
        let l = "2026/11/18 18:00:00 123 abc [INFO Client 1234] : ExileHero (Ranger) is now level 15";
        assert_eq!(
            parse_line(l),
            Some(LogEvent::LevelUp { name: "ExileHero".into(), class: "Ranger".into(), level: 15 })
        );
    }

    #[test]
    fn parses_russian_level_up() {
        let l = "2026/11/18 18:00:00 123 abc [INFO Client 1234] : ExileHero (Охотница) достигает 16 уровня";
        assert_eq!(
            parse_line(l),
            Some(LogEvent::LevelUp { name: "ExileHero".into(), class: "Охотница".into(), level: 16 })
        );
    }

    #[test]
    fn ignores_chat_and_noise() {
        assert_eq!(parse_line("[INFO Client 1] @From Someone: hi is now level 99"), None);
        assert_eq!(parse_line("[INFO Client 1] #Player: what level are you"), None);
        assert_eq!(parse_line("random text"), None);
    }

    #[test]
    fn tailer_reads_appended_lines_and_partial() {
        let dir = std::env::temp_dir().join(format!("poe-log-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Client.txt");
        std::fs::write(&p, "old line 1\nold line 2\n").unwrap();
        let (mut t, init) = Tailer::open(&p, 1024).unwrap();
        assert_eq!(init, vec!["old line 1", "old line 2"]);
        let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        write!(f, "new 1\nnew ").unwrap();
        assert_eq!(t.poll().unwrap(), vec!["new 1"]);
        write!(f, "2\r\n").unwrap();
        assert_eq!(t.poll().unwrap(), vec!["new 2"]);
        // truncation
        std::fs::write(&p, "fresh\n").unwrap();
        assert_eq!(t.poll().unwrap(), vec!["fresh"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn extracts_line_time() {
        assert_eq!(line_time("2026/11/18 18:14:31 192533578 1186a803 [DEBUG Client 1] x"), Some("18:14:31"));
        assert_eq!(line_time("garbage"), None);
        assert_eq!(line_time("Привет, мир! это не время лога"), None);
    }

    #[test]
    fn tailer_survives_missing_newline_then_many_polls() {
        let dir = std::env::temp_dir().join(format!("poe-log-test2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Client.txt");
        std::fs::write(&p, "").unwrap();
        let (mut t, init) = Tailer::open(&p, 1024).unwrap();
        assert!(init.is_empty());
        let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        for i in 0..50 {
            writeln!(f, "line {i}").unwrap();
            assert_eq!(t.poll().unwrap(), vec![format!("line {i}")]);
            assert!(t.poll().unwrap().is_empty());
        }
        drop(f);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn parses_vdf() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(parse_library_folders(vdf), vec![PathBuf::from(r"D:\SteamLibrary")]);
    }
}
