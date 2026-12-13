// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0

//! Host-side launcher configuration and library scanning. No media contents
//! are authority here: paths and file names are all this module reads.
//! The naming rules mirror the launcher's published behaviour — region and
//! revision brackets are match noise, `(Disc N)` is not, and one title with
//! several numbered discs is one library entry.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::{env, fs};

use crate::gui::sdl_pad;

/// Default internal cel rasterisation scale (2x the machine's picture).
pub const HD_INTERNAL_SCALE: u32 = 2;
/// Ceiling for the internal scale slider.
pub const MAX_INTERNAL_SCALE: u32 = 4;

/// ROM images run from the core's 64 KiB image upwards; a `.bin`/`.rom`
/// file outside this window is a disc track or something else, not a BIOS.
pub const BIOS_MIN_BYTES: u64 = 64 * 1024;
pub const BIOS_MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overdrive {
    #[default]
    Off,
    Fps30,
    Fps60,
}

impl Overdrive {
    fn from_fps(text: &str) -> Self {
        match text {
            "30" => Self::Fps30,
            "60" => Self::Fps60,
            _ => Self::Off,
        }
    }

    pub fn fps(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Fps30 => 30,
            Self::Fps60 => 60,
        }
    }
}

/// Launcher configuration, persisted as `key = value` lines in launcher.conf.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// The one folder the operator picks; everything below is discovered
    /// under it. `None` means no library has been chosen yet.
    pub library_dir: Option<PathBuf>,
    pub games_dir: PathBuf,
    pub media_dir: PathBuf,
    pub bios_dir: PathBuf,
    pub saves_dir: PathBuf,
    pub docs_dir: PathBuf,
    /// 1-based game index entered on the command line, stored 0-based.
    pub boot: Option<usize>,
    pub play: Option<usize>,
    pub bios_choice: Option<String>,
    pub configured: bool,
    pub texdir: Option<PathBuf>,
    /// (ROM stem, media set) -> artwork filename.
    pub name_map: HashMap<(String, String), String>,
    /// Titles hidden by disc file stem.
    pub hidden: HashSet<String>,
    pub resolve: bool,
    pub smooth: bool,
    pub pitch_fallback: Option<bool>,
    pub internal_scale: u32,
    /// "3D resolution": 1 is native, 2 to 4 re-rasterise cels at that
    /// multiple. Authority: host presentation only (CLEAN-ROOM.md section 6,
    /// SCOPE.md two products); the documented machine is unchanged.
    pub resolution_3d: u32,
    pub cpu_scale: u32,
    pub overdrive: Overdrive,
    /// Overclock: 0 is the documented machine, otherwise the CPU multiple.
    pub overclock: u32,
    /// Authority: host enhancement for overclock modes only (CLEAN-ROOM.md section 6); not the documented machine.
    /// Present a motion-interpolated picture for the repeated field of a
    /// 30 fps game (overclock only; one field of added latency).
    pub frame_generation: bool,
    /// Show the frame-rate readout over a running game.
    pub show_fps: bool,
    pub pad_primary: usize,
    pub pad_bind: Vec<(String, String)>,
}

/// Marker path of the built-in demo tile. It is not a file on disk: the
/// demonstration ROM is part of the app itself (`retro3do_core::rom::DEMO`).
pub const DEMO_PATH: &str = "spryte-builtin-demo";

/// One shelf entry: a title and every disc that belongs to it, in play order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub path: PathBuf,
    pub discs: Vec<PathBuf>,
    pub title: String,
    pub cover: Option<PathBuf>,
    pub cover_key: Option<String>,
    pub back: Option<PathBuf>,
    pub spine: Option<PathBuf>,
    pub disc_art: Option<PathBuf>,
    pub disc_key: Option<String>,
}

impl Game {
    /// Build a `CaseArt` descriptor from this entry's resolved media paths.
    pub fn case_art(&self) -> crate::gui::case_art::CaseArt {
        crate::gui::case_art::CaseArt {
            title: self.title.clone(),
            front: self.cover.clone(),
            back: self.back.clone(),
            spine: self.spine.clone(),
            disc: self.disc_art.clone(),
            discs: self.discs.len().max(1),
        }
    }

    /// The built-in demonstration title. It has no disc and no artwork: the
    /// machine boots the project's own ROM, so a fresh device can run it.
    pub fn demo() -> Self {
        Self {
            path: PathBuf::from(DEMO_PATH),
            discs: Vec::new(),
            title: "Spryte Original Hardware Demo".to_string(),
            cover: None,
            cover_key: None,
            back: None,
            spine: None,
            disc_art: None,
            disc_key: None,
        }
    }

    /// Whether this entry is the built-in demo rather than a scanned title.
    pub fn is_demo(&self) -> bool {
        self.discs.is_empty() && self.path == PathBuf::from(DEMO_PATH)
    }
}

/// The shelf's entries: the scanned library, then the built-in demo, which is
/// always the last tile so scanned indices never move.
pub fn library_games(cfg: &Config) -> Vec<Game> {
    let mut games = scan_games(cfg);
    games.push(Game::demo());
    games
}

/// The stock pad mapping from the shared SDL pad module.
pub fn default_bindings() -> Vec<(String, String)> {
    #[cfg(not(target_os = "android"))]
    {
        sdl_pad::default_bindings()
    }
    #[cfg(target_os = "android")]
    {
        Vec::new()
    }
}

/// A saved mapping as `A:South,B:East,…`.
pub fn bindings_to_text(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(three, sdl)| format!("{three}:{sdl}"))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn bindings_from_text(text: &str) -> Vec<(String, String)> {
    text.split(',')
        .filter_map(|pair| pair.split_once(':'))
        .map(|(three, sdl)| (three.trim().to_string(), sdl.trim().to_string()))
        .collect()
}

/// The app container's `Documents` folder, which the Files app shows when the
/// bundle sets `UIFileSharingEnabled`. On iOS `HOME` is the container root.
#[cfg(target_os = "ios")]
pub fn documents_dir() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join("Documents")
}

/// Settings, artwork cache and saves live in Application Support, out of the
/// person's sight; the games and BIOS files they supply live in Documents.
#[cfg(target_os = "ios")]
pub fn config_dir() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let dir = PathBuf::from(home).join("Library/Application Support/Spryte");
    let _ = fs::create_dir_all(&dir);
    dir
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn config_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("retro3do");
        }
    }
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(format!("{home}/.config/retro3do"))
}

#[cfg(target_os = "android")]
pub fn config_dir() -> PathBuf {
    let shared = PathBuf::from("/sdcard/fz10");
    if fs::create_dir_all(&shared).is_ok() {
        return shared;
    }
    let own = PathBuf::from("/storage/emulated/0/Android/data/com.crownpark.fz10/files/fz10");
    let _ = fs::create_dir_all(&own);
    own
}

pub fn settings_path() -> PathBuf {
    config_dir().join("launcher.conf")
}

/// Default folders, returned as (games, media, bios, saves, docs).
pub fn default_dirs() -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) {
    #[cfg(target_os = "ios")]
    {
        // Games and BIOS images are the person's files and sit in Documents,
        // where the Files app can reach them. The library root is the parent
        // of the games folder, so it is Documents itself: a CHD, BIN/CUE,
        // ISO or M3U dropped anywhere under it is found.
        let docs = documents_dir();
        let support = config_dir();
        for dir in [&docs.join("games"), &docs.join("bios")] {
            let _ = fs::create_dir_all(dir);
        }
        (
            docs.join("games"),
            support.join("media"),
            docs.join("bios"),
            support.join("saves"),
            support.join("docs"),
        )
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
        (
            PathBuf::from(format!("{home}/3do-library/games")),
            PathBuf::from(format!("{home}/StudioProjects/RetroMedia/media/3do")),
            PathBuf::from(format!("{home}/3do-library/bios")),
            PathBuf::from(format!("{home}/3do-library/saves")),
            PathBuf::from(format!("{home}/3do-library/docs")),
        )
    }
    #[cfg(target_os = "android")]
    {
        let root = config_dir();
        (
            root.join("games"),
            root.join("media"),
            root.join("bios"),
            root.join("saves"),
            root.join("docs"),
        )
    }
}

pub fn start_dir() -> PathBuf {
    config_dir()
}

impl Config {
    pub fn with_defaults() -> Self {
        let (games_dir, media_dir, bios_dir, saves_dir, docs_dir) = default_dirs();
        Self {
            library_dir: None,
            games_dir,
            media_dir,
            bios_dir,
            saves_dir,
            docs_dir,
            boot: None,
            play: None,
            bios_choice: None,
            configured: false,
            texdir: env::var_os("RETRO3DO_TEXDIR").map(PathBuf::from),
            name_map: HashMap::new(),
            hidden: HashSet::new(),
            resolve: false,
            smooth: false,
            pitch_fallback: None,
            internal_scale: HD_INTERNAL_SCALE,
            resolution_3d: 1,
            cpu_scale: 100,
            overdrive: Overdrive::Off,
            overclock: 0,
            frame_generation: false,
            show_fps: true,
            pad_primary: 0,
            pad_bind: default_bindings(),
        }
    }

    pub fn effective_overclock(&self) -> u32 {
        match self.overdrive {
            Overdrive::Off => self.overclock,
            Overdrive::Fps30 | Overdrive::Fps60 => 2,
        }
    }

    /// Point the library at `dir` and rescan it: named subfolders
    /// (`games`/`bios`/`media`/`docs`/`saves`) win where present; anything
    /// missing falls back to the library root itself, so a flat folder with
    /// everything mixed together works exactly as well as the tidy layout.
    pub fn apply_library(&mut self, dir: PathBuf) {
        let sub = |name: &str| {
            let candidate = dir.join(name);
            if candidate.is_dir() {
                candidate
            } else {
                dir.clone()
            }
        };
        self.saves_dir = dir.join("saves");
        // Never create the library itself: a moved folder must stay missing
        // so the app can say so instead of showing an empty shelf.
        if dir.is_dir() {
            let _ = fs::create_dir_all(&self.saves_dir);
        }
        self.games_dir = sub("games");
        self.bios_dir = sub("bios");
        self.media_dir = sub("media");
        self.docs_dir = sub("docs");
        self.library_dir = Some(dir);
    }

    /// Whether the chosen library folder has gone missing (moved or deleted)
    /// since it was last remembered.
    pub fn library_missing(&self) -> bool {
        self.library_dir.as_ref().is_some_and(|dir| !dir.is_dir())
    }

    /// The folder the scanner starts from: the remembered library when set,
    /// otherwise the parent of the default games folder. Named subfolders are
    /// never required — discovery walks this whole tree by file type.
    pub fn library_root(&self) -> &Path {
        self.library_dir
            .as_deref()
            .or_else(|| {
                self.games_dir
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
            })
            .unwrap_or(&self.games_dir)
    }

    /// Read remembered settings from `path`. Returns false when absent.
    pub fn load_settings_from(&mut self, path: &Path) -> bool {
        let Ok(text) = fs::read_to_string(path) else {
            return false;
        };
        let mut old_games = None;
        let mut old_bios = None;
        let mut old_media = None;
        let mut old_saves = None;
        let mut old_docs = None;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            match key.trim() {
                "library" => self.apply_library(PathBuf::from(value)),
                // Old four-path config, read once and migrated below.
                "games" => old_games = Some(PathBuf::from(value)),
                "bios" => old_bios = Some(PathBuf::from(value)),
                "media" => old_media = Some(PathBuf::from(value)),
                "saves" => old_saves = Some(PathBuf::from(value)),
                "docs" => old_docs = Some(PathBuf::from(value)),
                // Scanned names are stems; old configs stored a filename.
                "bios_file" => self.bios_choice = Some(bios_stem(value)),
                "smooth" => self.smooth = value == "true",
                "pitch_fallback" => self.pitch_fallback = value.parse().ok(),
                "internal_scale" => {
                    self.internal_scale = value
                        .parse()
                        .unwrap_or(HD_INTERNAL_SCALE)
                        .clamp(1, MAX_INTERNAL_SCALE);
                }
                "resolution_3d" => {
                    self.resolution_3d = value.parse().unwrap_or(1).clamp(1, MAX_INTERNAL_SCALE);
                }
                "texdir" => self.texdir = Some(PathBuf::from(value)),
                "cpu_scale" => self.cpu_scale = value.parse().unwrap_or(100).clamp(100, 150),
                "overclock" => self.overclock = value.parse().unwrap_or(0).min(2),
                "overdrive_fps" => self.overdrive = Overdrive::from_fps(value),
                "frame_generation" => self.frame_generation = value == "true",
                "show_fps" => self.show_fps = value != "false",
                "pad_primary" => self.pad_primary = value.parse().unwrap_or(0),
                "hidden" => self.hidden = value.split('|').map(str::to_string).collect(),
                "pad_bind" => {
                    let bind = bindings_from_text(value);
                    if !bind.is_empty() {
                        self.pad_bind = bind;
                    }
                }
                _ => {}
            }
        }
        // Migration: an old four-path config has no `library` key. Pick the
        // common parent of whichever old paths are present, so nobody has
        // to re-pick after an update.
        if self.library_dir.is_none() {
            let olds: Vec<PathBuf> = [old_games, old_bios, old_media, old_saves, old_docs]
                .into_iter()
                .flatten()
                .collect();
            if let Some(dir) = common_parent(&olds) {
                self.apply_library(dir);
            } else if let Some(games) = olds.first() {
                if let Some(parent) = games.parent() {
                    self.apply_library(parent.to_path_buf());
                }
            }
        }
        true
    }

    pub fn load_settings(&mut self) -> bool {
        self.load_settings_from(&settings_path())
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn pitch_fallback_enabled(&self) -> bool {
        self.pitch_fallback.unwrap_or(true)
    }

    /// Render the exact persisted text, so callers can write it to any path.
    pub fn settings_text(&self) -> String {
        let mut hidden: Vec<&str> = self.hidden.iter().map(String::as_str).collect();
        hidden.sort_unstable();
        format!(
            "library = {}\nbios_file = {}\nsmooth = {}\npitch_fallback = {}\ninternal_scale = {}\nresolution_3d = {}\ntexdir = {}\ncpu_scale = {}\noverclock = {}\noverdrive_fps = {}\nframe_generation = {}\nshow_fps = {}\npad_primary = {}\npad_bind = {}\nhidden = {}\n",
            self.library_dir
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            self.bios_choice.clone().unwrap_or_default(),
            self.smooth,
            match self.pitch_fallback {
                Some(true) => "true",
                Some(false) => "false",
                None => "auto",
            },
            self.internal_scale,
            self.resolution_3d,
            self.texdir
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            self.cpu_scale,
            self.overclock,
            self.overdrive.fps(),
            self.frame_generation,
            self.show_fps,
            self.pad_primary,
            bindings_to_text(&self.pad_bind),
            hidden.join("|"),
        )
    }

    pub fn save_settings_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("create config dir {}: {error}", parent.display()))?;
        }
        fs::write(path, self.settings_text())
            .map_err(|error| format!("write {}: {error}", path.display()))
    }

    pub fn save_settings(&self) -> Result<(), String> {
        self.save_settings_to(&settings_path())
    }

    /// Usage text for the GUI binary.
    pub const USAGE: &str =
        "usage: retro3do-gui [--library D] [--texdir D] [--boot N] [--play N] [--resolve]";

    /// Read settings, then apply command-line overrides. `--resolve` is a
    /// valueless flag; every other flag takes the next argument.
    pub fn from_args() -> Result<Self, String> {
        Self::from_args_at(env::args().skip(1), &settings_path())
    }

    /// [`Self::from_args`] with an explicit config path. Tests and headless
    /// probes use this so they can never write the operator's launcher.conf.
    pub fn from_args_at(args: impl Iterator<Item = String>, path: &Path) -> Result<Self, String> {
        let previous = fs::read_to_string(path).unwrap_or_default();
        let migrated = !previous
            .lines()
            .any(|line| line.trim_start().starts_with("library ="))
            && previous.lines().any(|line| {
                matches!(
                    line.split_once('=').map(|(key, _)| key.trim()),
                    Some("games" | "bios" | "saves" | "media" | "docs")
                )
            });
        let mut cfg = Self::with_defaults();
        cfg.configured = cfg.load_settings_from(path);
        // The iPhone and iPad app has one library, Documents, and ships its
        // own boot ROM; there is no folder to pick, so no first-run setup.
        #[cfg(target_os = "ios")]
        {
            cfg.configured = true;
        }
        // Convert an old four-path config once, on disk as well as in memory,
        // before applying temporary command-line overrides.
        if migrated && cfg.library_dir.is_some() {
            cfg.save_settings_to(path)?;
        }
        let mut args = args;
        let mut library = None;
        let mut resolve = false;
        while let Some(arg) = args.next() {
            if arg == "--resolve" {
                resolve = true;
                continue;
            }
            if arg == "-h" || arg == "--help" {
                return Err(Self::USAGE.to_string());
            }
            let value = args.next().ok_or_else(|| format!("{arg} wants a value"))?;
            match arg.as_str() {
                "--library" => library = Some(value),
                "--texdir" => cfg.texdir = Some(PathBuf::from(value)),
                "--boot" | "--play" => {
                    let index = value
                        .parse::<usize>()
                        .ok()
                        .filter(|number| *number >= 1)
                        .map(|number| number - 1);
                    if arg == "--boot" {
                        cfg.boot = index;
                    } else {
                        cfg.play = index;
                    }
                }
                other => return Err(format!("unknown argument: {other}")),
            }
        }
        if let Some(dir) = library {
            cfg.apply_library(PathBuf::from(dir));
            cfg.configured = true;
        }
        cfg.resolve = resolve;
        cfg.name_map = load_name_map(&cfg);
        Ok(cfg)
    }
}

/// Bracketed words that say where or which revision a dump is, not its title.
const TAG_WORDS: &[&str] = &[
    "usa",
    "europe",
    "japan",
    "korea",
    "asia",
    "australia",
    "brazil",
    "canada",
    "china",
    "germany",
    "france",
    "italy",
    "spain",
    "uk",
    "netherlands",
    "sweden",
    "norway",
    "finland",
    "denmark",
    "portugal",
    "poland",
    "russia",
    "czech",
    "republic",
    "greece",
    "turkey",
    "israel",
    "arabic",
    "hebrew",
    "hindi",
    "taiwan",
    "world",
    "intl",
    "international",
    "multi",
    "en",
    "fr",
    "de",
    "es",
    "it",
    "ja",
    "ko",
    "pt",
    "nl",
    "sv",
    "no",
    "da",
    "fi",
    "pl",
    "ru",
    "cs",
    "el",
    "tr",
    "zh",
    "ar",
    "he",
    "hi",
    "th",
    "vi",
    "id",
    "ms",
    "re",
    "rev",
    "beta",
    "demo",
    "proto",
    "prototype",
    "alpha",
    "prerelease",
    "trial",
    "debug",
];

/// A bracket is a tag only when every word in it is a tag word, a revision or
/// a number. `(Disc 2)` deliberately fails, so it survives normalisation.
pub fn is_tag_group(content: &str) -> bool {
    let mut any = false;
    for word in content.split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        any = true;
        let lower = word.to_lowercase();
        if TAG_WORDS.contains(&lower.as_str()) || word.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let revision = |stem: &str| {
            lower.len() > stem.len()
                && lower.starts_with(stem)
                && lower[stem.len()..].chars().all(|c| c.is_ascii_digit())
        };
        if revision("re") || revision("rev") || revision("v") {
            continue;
        }
        return false;
    }
    any
}

/// Canonical match key for a file stem: tags gone, `(Disc N)` kept,
/// punctuation folded, "the" dropped.
pub fn normalize(stem: &str) -> String {
    let mut out = String::new();
    let mut rest = stem;
    loop {
        let Some(start) = rest.find(['(', '[']) else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find([')', ']']) else {
            out.push_str(&rest[start..]);
            break;
        };
        let content = &after[..end];
        if !is_tag_group(content) {
            out.push(' ');
            out.push_str(content);
            out.push(' ');
        }
        rest = &after[end + 1..];
    }
    let mut folded = String::new();
    for ch in out.chars() {
        if ch == '&' {
            folded.push_str(" and ");
        } else if ch.is_alphanumeric() {
            folded.extend(ch.to_lowercase());
        } else {
            folded.push(' ');
        }
    }
    folded
        .split_whitespace()
        .filter(|word| *word != "the")
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_string()
}

/// Canonical path key: existing paths agree even with different spellings.
pub fn path_key(path: &Path) -> PathBuf {
    if path.exists() {
        fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

/// The common ancestor every path in `paths` sits under, when there is one.
pub fn common_parent(paths: &[PathBuf]) -> Option<PathBuf> {
    let mut parents = paths.iter().filter_map(|path| path.parent());
    let first = parents.next()?;
    if parents.all(|parent| parent == first) {
        Some(first.to_path_buf())
    } else {
        None
    }
}

/// Files anywhere under `dir`, at any depth, whose extension matches one of
/// `exts`. The `saves` folder and dotfiles are never descended into, so a
/// save file never masquerades as a game or a BIOS image.
pub fn scan_tree(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    scan_tree_excluding(dir, exts, &[])
}

fn scan_tree_excluding(dir: &Path, exts: &[&str], skip_prefixes: &[&str]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    scan_tree_into(dir, exts, skip_prefixes, &mut found);
    found.sort();
    found
}

fn scan_tree_into(dir: &Path, exts: &[&str], skip_prefixes: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let skip = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    let lower = name.to_ascii_lowercase();
                    lower == "saves"
                        || name.starts_with('.')
                        || skip_prefixes.iter().any(|prefix| lower.starts_with(prefix))
                });
            if !skip {
                scan_tree_into(&path, exts, skip_prefixes, out);
            }
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| exts.iter().any(|want| ext.eq_ignore_ascii_case(want)))
        {
            out.push(path);
        }
    }
}

/// A `.bin`/`.rom` file sized like a BIOS ROM rather than a disc image.
pub fn is_bios_sized(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|meta| (BIOS_MIN_BYTES..=BIOS_MAX_BYTES).contains(&meta.len()))
}

/// The BIOS the launcher should default to when none is remembered:
/// `panafz1.bin` by name, else `panafz10.bin`, else whatever sorts first.
pub fn default_bios_choice(names: &[String]) -> Option<String> {
    names
        .iter()
        .find(|name| name.eq_ignore_ascii_case("panafz1"))
        .or_else(|| {
            names
                .iter()
                .find(|name| name.eq_ignore_ascii_case("panafz10"))
        })
        .or_else(|| names.first())
        .cloned()
}

/// Files in `dir` whose extension matches one of `exts`, sorted by path.
pub fn scan_dir(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| exts.iter().any(|want| ext.eq_ignore_ascii_case(want)))
        })
        .collect();
    found.sort();
    found
}

/// Read the explicit artwork name map. The map beside the games folder wins
/// over one in the media folder; the first non-empty file is the answer.
pub fn load_name_map(cfg: &Config) -> HashMap<(String, String), String> {
    let mut candidates = vec![cfg.library_root().join("name-map.tsv")];
    if let Some(parent) = cfg.games_dir.parent() {
        candidates.push(parent.join("name-map.tsv"));
    }
    candidates.push(cfg.media_dir.join("name-map.tsv"));
    for path in candidates {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let mut map = HashMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() < 3 {
                continue;
            }
            map.insert(
                (fields[0].trim().to_string(), fields[1].trim().to_string()),
                fields[2].trim().to_string(),
            );
        }
        if !map.is_empty() {
            return map;
        }
    }
    HashMap::new()
}

/// Name a disc number in `title`, e.g. `Game (Disc 2 of 3)` -> ("Game", 2).
/// Words merely containing "disc" ("Discography") and bare `(Disc)` do not
/// count. Numbers 1..=99 only.
pub fn disc_tag(title: &str) -> Option<(String, usize)> {
    let lower = title.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for word in ["disc", "disk", "cd"] {
        let mut from = 0;
        while let Some(relative) = lower[from..].find(word) {
            let at = from + relative;
            let before_ok = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
            let after = at + word.len();
            let after_ok = bytes
                .get(after)
                .is_none_or(|byte| !byte.is_ascii_alphabetic());
            from = after;
            if !before_ok || !after_ok {
                continue;
            }
            let mut cursor = after;
            while bytes
                .get(cursor)
                .is_some_and(|byte| byte.is_ascii_whitespace())
            {
                cursor += 1;
            }
            while bytes
                .get(cursor)
                .is_some_and(|byte| matches!(byte, b'-' | b'_' | b'.' | b':'))
            {
                cursor += 1;
            }
            let digits_start = cursor;
            while bytes.get(cursor).is_some_and(u8::is_ascii_digit) {
                cursor += 1;
            }
            let digits = &lower[digits_start..cursor];
            if digits.is_empty() || digits.len() > 2 {
                continue;
            }
            let Ok(number) = digits.parse::<usize>() else {
                continue;
            };
            if number == 0 {
                continue;
            }
            let base = title[..at]
                .trim()
                .trim_end_matches(|ch: char| ch.is_whitespace() || "-_.:([{,".contains(ch))
                .trim();
            if !base.is_empty() {
                return Some((base.to_string(), number));
            }
        }
    }
    None
}

/// Merge numbered discs of one title into a single shelf entry. The lowest
/// numbered disc is the primary; sets without a disc 1 still offer their
/// lowest available disc.
pub fn fold_disc_sets(games: &mut Vec<Game>) {
    let mut folded: Vec<Game> = Vec::with_capacity(games.len());
    let mut groups: Vec<(String, Vec<(usize, Game)>)> = Vec::new();
    for game in games.drain(..) {
        if let Some((stem, number)) = disc_tag(&game.title) {
            if let Some((key, group)) = groups
                .iter_mut()
                .find(|(key, _)| key.eq_ignore_ascii_case(&stem))
            {
                let _ = key;
                group.push((number, game));
            } else {
                groups.push((stem, vec![(number, game)]));
            }
        } else {
            folded.push(game);
        }
    }
    for (stem, mut group) in groups {
        group.sort_by_key(|(number, _)| *number);
        let mut members = group.into_iter();
        if let Some((_, mut primary)) = members.next() {
            primary.title = stem;
            for (_, disc) in members {
                primary.discs.extend(disc.discs);
                if primary.cover.is_none() {
                    primary.cover = disc.cover;
                    primary.cover_key = disc.cover_key;
                }
                if primary.back.is_none() {
                    primary.back = disc.back;
                }
                if primary.spine.is_none() {
                    primary.spine = disc.spine;
                }
                if primary.disc_art.is_none() {
                    primary.disc_art = disc.disc_art;
                    primary.disc_key = disc.disc_key;
                }
            }
            folded.push(primary);
        }
    }
    *games = folded;
}

/// Exact normalised names win; otherwise the longest matching substring.
fn match_media<'a>(stem: &str, candidates: &'a [PathBuf]) -> Option<&'a PathBuf> {
    if let Some(exact) = candidates
        .iter()
        .find(|path| normalize(&file_stem(path)) == stem)
    {
        return Some(exact);
    }
    let mut best: Option<(usize, &PathBuf)> = None;
    for path in candidates {
        let key = normalize(&file_stem(path));
        if key.is_empty() || stem.is_empty() || !(stem.contains(&key) || key.contains(stem)) {
            continue;
        }
        if best.is_none_or(|(length, _)| key.len() > length) {
            best = Some((key.len(), path));
        }
    }
    best.map(|(_, path)| path)
}

pub fn resolve_media(
    cfg: &Config,
    rom_stem: &str,
    sets: &[&str],
    candidates: &[PathBuf],
) -> Option<PathBuf> {
    for set in sets {
        if let Some(file) = cfg
            .name_map
            .get(&(rom_stem.to_string(), (*set).to_string()))
        {
            if let Some(path) = candidates.iter().find(|path| {
                path.parent()
                    .and_then(|parent| parent.file_name())
                    .is_some_and(|name| name == *set)
                    && path.file_name().is_some_and(|name| name == file.as_str())
            }) {
                return Some(path.clone());
            }
        }
    }
    if let Some(path) = match_media(&normalize(rom_stem), candidates) {
        return Some(path.clone());
    }
    if let Some((base, _)) = disc_tag(rom_stem) {
        return resolve_media(cfg, &base, sets, candidates);
    }
    None
}

/// The scan in `media/discs` for this title. A numbered game wants its own
/// disc; a single-disc game wants disc 1, falling back to another numbered
/// scan only if that is all there is. Never returns a cover.
pub fn resolve_disc_scan(cfg: &Config, stem: &str, scans: &[PathBuf]) -> Option<PathBuf> {
    if let Some(file) = cfg.name_map.get(&(stem.to_string(), "discs".to_string())) {
        if let Some(path) = scans
            .iter()
            .find(|path| path.file_name().is_some_and(|name| name == file.as_str()))
        {
            return Some(path.clone());
        }
    }
    let (want_base, want_number) = match disc_tag(stem) {
        Some((base, number)) => (normalize(&base), Some(number)),
        None => (normalize(stem), None),
    };
    let mut best: Option<(u8, &PathBuf)> = None;
    for scan in scans {
        let name = file_stem(scan);
        let (base, number, tagged) = match disc_tag(&name) {
            Some((base, number)) => (normalize(&base), number, true),
            None => (normalize(&name), 1, false),
        };
        if base != want_base {
            continue;
        }
        let score = match want_number {
            Some(want) => {
                if tagged {
                    if want != number {
                        continue;
                    }
                    0
                } else {
                    // An untagged scan is the generic cover for the set: exact
                    // for disc 1, a weaker fallback for later discs.
                    u8::from(want != 1)
                }
            }
            None => u8::from(number != 1),
        };
        if best.is_none_or(|(old, _)| score < old) {
            best = Some((score, scan));
        }
    }
    best.map(|(_, path)| path.clone())
}

/// Print where every discovered game finds each media set, or `-`.
pub fn resolve_report(cfg: &Config) {
    let root = cfg.library_root();
    let sets = [
        "box2d",
        "boxback",
        "spine",
        "discs",
        "cartridges",
        "images",
        "marquee",
        "titles",
        "fanarts",
        "thumbnails",
    ];
    let images = scan_media(cfg);
    let cue_bins = cue_referenced_bins(root);
    let per_set: Vec<(&str, Vec<PathBuf>)> =
        sets.iter().map(|set| (*set, images.clone())).collect();
    for path in scan_tree(root, &["chd", "iso", "cue", "bin"]) {
        let is_bin = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("bin"));
        if is_bin && (is_bios_sized(&path) || cue_bins.contains(&path_key(&path))) {
            continue;
        }
        let stem = file_stem(&path);
        let show = |value: Option<PathBuf>| {
            value.map_or_else(|| "-".to_string(), |p| p.display().to_string())
        };
        println!(
            "{stem}\tcover\t{}",
            show(resolve_media(
                cfg,
                &stem,
                &["box2d", "images", "thumbnails", "titles"],
                &images
            ))
        );
        for (set, candidates) in &per_set {
            println!(
                "{stem}\t{set}\t{}",
                show(resolve_media(cfg, &stem, &[set], candidates))
            );
        }
    }
}

/// Filter artwork candidates by parent folder name. When `fallback_unscoped`
/// is true, images outside the dedicated `boxback`/`spine`/`discs` folders are
/// accepted if none match `sets` (supporting a flat library folder).
fn media_for_sets(candidates: &[PathBuf], sets: &[&str], fallback_unscoped: bool) -> Vec<PathBuf> {
    let parent_is = |path: &Path, names: &[&str]| {
        path.parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            .is_some_and(|name| names.iter().any(|want| name.eq_ignore_ascii_case(want)))
    };
    let in_sets: Vec<PathBuf> = candidates
        .iter()
        .filter(|path| parent_is(path, sets))
        .cloned()
        .collect();
    if !in_sets.is_empty() || !fallback_unscoped {
        return in_sets;
    }
    candidates
        .iter()
        .filter(|path| !parent_is(path, &["boxback", "spine", "discs"]))
        .cloned()
        .collect()
}

/// The library shelf: disc images and `.m3u` playlists, with artwork matched
/// from the media folder's named sets.
pub fn scan_games(cfg: &Config) -> Vec<Game> {
    let root = cfg.library_root();
    // Artwork is found by extension anywhere under the library, not only in
    // conventionally named media sets; a flat folder works the same way.
    let media = scan_media(cfg);
    let cover_media = media_for_sets(&media, &["box2d", "images", "thumbnails", "titles"], true);
    let back_media = media_for_sets(&media, &["boxback"], false);
    let spine_media = media_for_sets(&media, &["spine"], false);
    let disc_media = media_for_sets(&media, &["discs"], false);
    let mut games = Vec::new();

    // m3u files fix disc order and claim their listed images.
    let mut listed = HashSet::new();
    let mut sets: Vec<(String, Vec<PathBuf>)> = Vec::new();
    for list in scan_tree(root, &["m3u"]) {
        let Ok(text) = fs::read_to_string(&list) else {
            continue;
        };
        let dir = list.parent().unwrap_or(root);
        let mut discs = Vec::new();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim().trim_matches(['"', '\'']);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let path = PathBuf::from(line);
            let path = if path.is_absolute() {
                path
            } else {
                dir.join(path)
            };
            discs.push(path_key(&path));
        }
        if !discs.is_empty() {
            listed.extend(discs.iter().cloned());
            sets.push((file_stem(&list), discs));
        }
    }

    // Collect .bin tracks referenced by .cue sheets so a .cue/.bin pair
    // produces one library entry rather than two.
    let cue_bins = cue_referenced_bins(root);

    // The host image reader accepts .chd, .iso and .bin/.cue (image.rs);
    // .img is not a format the core can open, so it never enters the shelf.
    for path in scan_tree(root, &["chd", "iso", "cue", "bin"]) {
        let is_bin = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("bin"));
        if is_bin && (is_bios_sized(&path) || cue_bins.contains(&path_key(&path))) {
            continue;
        }
        if listed.contains(&path_key(&path)) {
            continue;
        }
        let stem = file_stem(&path);
        let cover = resolve_media(
            cfg,
            &stem,
            &["box2d", "images", "thumbnails", "titles"],
            &cover_media,
        );
        let back = resolve_media(cfg, &stem, &["boxback"], &back_media);
        let spine = resolve_media(cfg, &stem, &["spine"], &spine_media);
        let label = resolve_disc_scan(cfg, &stem, &disc_media);
        games.push(Game {
            cover_key: cover.as_ref().map(|p| p.display().to_string()),
            disc_key: label.as_ref().map(|p| p.display().to_string()),
            discs: vec![path.clone()],
            path,
            title: stem,
            cover,
            back,
            spine,
            disc_art: label,
        });
    }
    fold_disc_sets(&mut games);

    for (title, discs) in sets {
        if discs.is_empty() {
            continue;
        }
        let first = discs.first().cloned().unwrap_or_default();
        let cover = resolve_media(
            cfg,
            &title,
            &["box2d", "images", "thumbnails", "titles"],
            &cover_media,
        );
        let back = resolve_media(cfg, &title, &["boxback"], &back_media);
        let spine = resolve_media(cfg, &title, &["spine"], &spine_media);
        let label = resolve_disc_scan(cfg, &title, &disc_media);
        games.push(Game {
            cover_key: cover.as_ref().map(|p| p.display().to_string()),
            disc_key: label.as_ref().map(|p| p.display().to_string()),
            path: first,
            discs,
            title,
            cover,
            back,
            spine,
            disc_art: label,
        });
    }
    games.sort_by(|a, b| a.title.cmp(&b.title));
    games
}

pub fn scan_bios(cfg: &Config) -> Vec<String> {
    let mut names: Vec<String> = bios_candidates(cfg.library_root())
        .iter()
        .map(|path| file_stem(path))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Artwork of every supported image type, found anywhere under the library
/// (skipping `docs` page scans and `texpack*` replacement tiles).
pub fn scan_media(cfg: &Config) -> Vec<PathBuf> {
    scan_tree_excluding(
        cfg.library_root(),
        &["png", "jpg", "jpeg"],
        &["docs", "texpack"],
    )
}

/// Documentation found anywhere under the library, by extension.
pub fn scan_docs(cfg: &Config) -> Vec<PathBuf> {
    scan_tree(
        cfg.library_root(),
        &["pdf", "txt", "md", "html", "htm", "nfo"],
    )
}

/// Scanned BIOS names are stems; old configs stored file names with `.bin`.
pub fn bios_stem(name: &str) -> String {
    Path::new(name.trim())
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// `.bin` files referenced by any `.cue` sheet under `root` (or sharing its stem).
fn cue_referenced_bins(root: &Path) -> HashSet<PathBuf> {
    let mut cue_bins = HashSet::new();
    for cue in scan_tree(root, &["cue"]) {
        let dir = cue.parent().unwrap_or(root);
        let sibling_bin = cue.with_extension("bin");
        if sibling_bin.is_file() {
            cue_bins.insert(path_key(&sibling_bin));
        }
        if let Ok(text) = fs::read_to_string(&cue) {
            for line in text.lines() {
                let trimmed = line.trim();
                let Some(rest) = trimmed
                    .strip_prefix("FILE ")
                    .or_else(|| trimmed.strip_prefix("file "))
                else {
                    continue;
                };
                let target = if let Some(quoted) = rest.strip_prefix('"') {
                    quoted.split('"').next()
                } else {
                    rest.split_whitespace().next()
                };
                if let Some(name) = target.filter(|s| !s.is_empty()) {
                    let bin_path = dir.join(name);
                    if bin_path.is_file() {
                        cue_bins.insert(path_key(&bin_path));
                    }
                }
            }
        }
    }
    cue_bins
}

/// BIOS candidates: `.bin`/`.rom` files sized like a real ROM, found
/// anywhere under `dir`, excluding `.bin` tracks referenced by `.cue` sheets.
pub fn bios_candidates(dir: &Path) -> Vec<PathBuf> {
    let cue_bins = cue_referenced_bins(dir);
    scan_tree(dir, &["bin", "rom"])
        .into_iter()
        .filter(|path| {
            let is_rom = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rom"));
            is_rom || (is_bios_sized(path) && !cue_bins.contains(&path_key(path)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/config-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("games")).unwrap();
        fs::create_dir_all(root.join("media")).unwrap();
        root
    }

    fn cfg_at(root: &Path) -> Config {
        let mut cfg = Config::with_defaults();
        cfg.games_dir = root.join("games");
        cfg.media_dir = root.join("media");
        cfg.bios_dir = root.join("bios");
        cfg.saves_dir = root.join("saves");
        cfg.docs_dir = root.join("docs");
        cfg
    }

    fn game(title: &str, disc: &str) -> Game {
        Game {
            path: PathBuf::from(disc),
            discs: vec![PathBuf::from(disc)],
            title: title.to_string(),
            cover: None,
            cover_key: None,
            back: None,
            spine: None,
            disc_art: None,
            disc_key: None,
        }
    }

    #[test]
    fn disc_tag_reads_shipped_shapes_and_ignores_near_misses() {
        for (title, number) in [
            ("Game (Disc 2)", 2),
            ("Game (Disc 2 of 3)", 2),
            ("Game [Disc 3]", 3),
            ("Game Disc 2", 2),
            ("Game Disk 4", 4),
            ("Game CD2", 2),
            ("Game CD 2", 2),
            ("Game - Disk 4", 4),
            ("Game (Disc 10)", 10),
        ] {
            let (base, got) = disc_tag(title).unwrap_or_else(|| panic!("{title}"));
            assert_eq!(base, "Game", "{title}");
            assert_eq!(got, number, "{title}");
        }
        for title in [
            "Abcd2",
            "Disco Elysium",
            "CD-i Adventure",
            "Game (Disc)",
            "Game (Disc 0)",
            "2CD Collection",
        ] {
            assert_eq!(disc_tag(title), None, "{title}");
        }
    }

    #[test]
    fn fold_keeps_one_entry_per_title_in_disc_order() {
        let mut games = vec![
            game("Saga (Disc 2)", "two.chd"),
            game("Tale (USA)", "tale.chd"),
            game("Saga (Disc 1)", "one.chd"),
            game("Saga (Disc 3)", "three.chd"),
        ];
        fold_disc_sets(&mut games);
        assert_eq!(games.len(), 2);
        let saga = games.iter().find(|g| g.title == "Saga").unwrap();
        assert_eq!(saga.path, PathBuf::from("one.chd"));
        assert_eq!(
            saga.discs,
            vec![
                PathBuf::from("one.chd"),
                PathBuf::from("two.chd"),
                PathBuf::from("three.chd")
            ]
        );
    }

    #[test]
    fn a_set_without_disc_one_still_offers_its_lowest_disc() {
        let mut games = vec![
            game("Saga (Disc 3)", "three.chd"),
            game("Saga (Disc 2)", "two.chd"),
        ];
        fold_disc_sets(&mut games);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].path, PathBuf::from("two.chd"));
    }

    #[test]
    fn scanning_a_synthetic_multidisc_layout_makes_one_entry_per_title() {
        let root = scratch("scan");
        let games = root.join("games");
        let media = root.join("media");
        for set in ["box2d", "discs"] {
            fs::create_dir_all(media.join(set)).unwrap();
        }
        for file in [
            "Zeta.iso",
            "Alpha (USA).chd",
            "Alpha (Disc 2).chd",
            "Solo.cue",
        ] {
            fs::write(games.join(file), b"x").unwrap();
        }
        fs::write(
            games.join("Alpha.m3u"),
            "# playlist\n\"Alpha (USA).chd\"\n./Alpha (Disc 2).chd\n",
        )
        .unwrap();
        fs::write(media.join("box2d").join("Alpha (USA).png"), b"x").unwrap();
        fs::write(media.join("discs").join("Alpha (USA).png"), b"x").unwrap();
        let cfg = cfg_at(&root);
        let found = scan_games(&cfg);
        let titles: Vec<&str> = found.iter().map(|game| game.title.as_str()).collect();
        assert_eq!(titles, vec!["Alpha", "Solo", "Zeta"]);
        let alpha = &found[0];
        assert_eq!(alpha.discs.len(), 2);
        assert!(alpha.cover.is_some());
        assert!(alpha.disc_art.is_some());
    }

    #[test]
    fn normalize_drops_region_and_revision_but_keeps_disc() {
        assert_eq!(normalize("The Game (USA) (Europe) (Rev 1)"), "game");
        assert_eq!(
            normalize("Alone in the Dark (Disc 2)"),
            "alone in dark disc 2"
        );
        assert_eq!(normalize("A & B"), "a and b");
    }

    #[test]
    fn an_exact_name_beats_a_longer_substring() {
        let root = scratch("exact");
        let media = root.join("media");
        fs::create_dir_all(media.join("images")).unwrap();
        let exact = media.join("images").join("Alone in the Dark.png");
        let longer = media.join("images").join("Alone in the Dark 2.png");
        fs::write(&exact, b"x").unwrap();
        fs::write(&longer, b"x").unwrap();
        let candidates = scan_dir(&media.join("images"), &["png"]);
        assert_eq!(
            resolve_media(
                &cfg_at(&root),
                "Alone in the Dark (USA)",
                &["images"],
                &candidates
            ),
            Some(exact)
        );
    }

    #[test]
    fn name_map_names_the_file_when_the_names_disagree() {
        let root = scratch("map");
        let games = root.join("games");
        let media = root.join("media");
        fs::create_dir_all(media.join("box2d")).unwrap();
        let art = media.join("box2d").join("mapped.png");
        fs::write(&art, b"x").unwrap();
        fs::write(
            games.parent().unwrap().join("name-map.tsv"),
            "Odd Rom\tbox2d\tmapped.png\n",
        )
        .unwrap();
        let mut cfg = cfg_at(&root);
        cfg.name_map = load_name_map(&cfg);
        let candidates = scan_dir(&media.join("box2d"), &["png"]);
        assert_eq!(
            resolve_media(&cfg, "Odd Rom", &["box2d"], &candidates),
            Some(art)
        );
    }

    #[test]
    fn a_disc_scan_is_never_the_cover() {
        let root = scratch("disc-art");
        let media = root.join("media");
        for set in ["discs", "box2d"] {
            fs::create_dir_all(media.join(set)).unwrap();
        }
        let scan = media.join("discs").join("Some Game (USA).png");
        fs::write(&scan, b"x").unwrap();
        fs::write(media.join("box2d").join("Some Game (USA).png"), b"y").unwrap();
        let cfg = cfg_at(&root);
        let scans = scan_dir(&media.join("discs"), &["png"]);
        assert_eq!(resolve_disc_scan(&cfg, "Other Game (USA)", &scans), None);
        let mut disc_two = scans.clone();
        disc_two.push(scan.clone());
        assert_eq!(
            resolve_disc_scan(&cfg, "Some Game (USA)", &disc_two),
            Some(scan)
        );
    }

    #[test]
    fn launcher_conf_roundtrips_the_library_folder_and_controls() {
        let root = scratch("config");
        let path = root.join("nested").join("launcher.conf");
        let mut cfg = Config::with_defaults();
        cfg.apply_library(root.clone());
        cfg.bios_choice = Some("panafz10".to_string());
        cfg.cpu_scale = 125;
        cfg.internal_scale = 3;
        cfg.resolution_3d = 4;
        cfg.smooth = true;
        cfg.pitch_fallback = Some(false);
        cfg.pad_primary = 2;
        cfg.hidden.insert("Secret.chd".to_string());
        cfg.save_settings_to(&path).unwrap();
        let mut loaded = Config::with_defaults();
        assert!(loaded.load_settings_from(&path));
        assert_eq!(loaded, cfg);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("bios_file = panafz10"));
        assert!(text.starts_with("library = "));
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn pitch_fallback_defaults_on_and_preserves_explicit_settings() {
        let root = scratch("audio-default");
        let path = root.join("launcher.conf");
        for smooth in [false, true] {
            for override_setting in [None, Some(false), Some(true)] {
                let mut text = format!("library = {}\nsmooth = {smooth}\n", root.display());
                if let Some(enabled) = override_setting {
                    text.push_str(&format!("pitch_fallback = {enabled}\n"));
                }
                fs::write(&path, text).unwrap();
                let mut cfg = Config::with_defaults();
                assert!(cfg.load_settings_from(&path));
                assert_eq!(cfg.smooth, smooth);
                assert_eq!(cfg.pitch_fallback, override_setting);
                assert_eq!(
                    cfg.pitch_fallback_enabled(),
                    override_setting.unwrap_or(true)
                );
                cfg.save_settings_to(&path).unwrap();
                let mut restored = Config::with_defaults();
                assert!(restored.load_settings_from(&path));
                assert_eq!(restored.pitch_fallback, override_setting);
            }
        }
    }

    #[test]
    fn an_old_four_path_config_migrates_to_one_library_folder() {
        let root = scratch("migrate");
        let path = root.join("launcher.conf");
        fs::write(
            &path,
            format!(
                "games = {}\nbios = {}\nsaves = {}\nmedia = {}\ndocs = {}\nbios_file = panafz1.bin\n",
                root.join("games").display(),
                root.join("bios").display(),
                root.join("saves").display(),
                root.join("media").display(),
                root.join("docs").display(),
            ),
        )
        .unwrap();
        let mut cfg = Config::with_defaults();
        assert!(cfg.load_settings_from(&path));
        assert_eq!(cfg.library_dir, Some(root.clone()));
        assert_eq!(cfg.games_dir, root.join("games"));
        assert_eq!(cfg.bios_choice.as_deref(), Some("panafz1"));
    }

    #[test]
    fn apply_library_scans_a_tidy_nested_layout() {
        let root = scratch("library-nested");
        fs::create_dir_all(root.join("games")).unwrap();
        fs::create_dir_all(root.join("bios")).unwrap();
        fs::create_dir_all(root.join("media").join("box2d")).unwrap();
        fs::write(root.join("games").join("Star Control II.chd"), b"x").unwrap();
        fs::write(root.join("bios").join("panafz1.bin"), vec![0u8; 1_048_576]).unwrap();
        fs::write(root.join("bios").join("panafz10.bin"), vec![0u8; 1_048_576]).unwrap();
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("media").join("box2d").join("cover.png"), b"x").unwrap();
        fs::write(root.join("docs").join("manual.pdf"), b"x").unwrap();

        let mut cfg = Config::with_defaults();
        cfg.apply_library(root.clone());
        assert!(!cfg.library_missing());
        let games = scan_games(&cfg);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "Star Control II");
        let bios = scan_bios(&cfg);
        assert_eq!(bios.len(), 2);
        assert_eq!(
            default_bios_choice(&bios),
            Some("panafz1".to_string()),
            "panafz1 is the sensible default when present"
        );
        assert!(cfg.saves_dir.is_dir(), "saves is created under the library");
        assert_eq!(scan_media(&cfg).len(), 1, "artwork found under the library");
        assert_eq!(scan_docs(&cfg).len(), 1, "docs found under the library");
    }

    #[test]
    fn apply_library_scans_a_flat_layout_with_everything_mixed_together() {
        let root = scratch("library-flat");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Star Control II.chd"), b"x").unwrap();
        fs::write(root.join("Alone in the Dark.iso"), b"x").unwrap();
        fs::write(root.join("panafz1.bin"), vec![0u8; 1_048_576]).unwrap();
        fs::write(root.join("cover.png"), b"x").unwrap();
        fs::write(root.join("manual.pdf"), b"x").unwrap();

        let mut cfg = Config::with_defaults();
        cfg.apply_library(root.clone());
        let games = scan_games(&cfg);
        let titles: Vec<&str> = games.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(titles, vec!["Alone in the Dark", "Star Control II"]);
        let bios = scan_bios(&cfg);
        assert_eq!(bios, vec!["panafz1".to_string()]);
        assert_eq!(scan_media(&cfg).len(), 1, "flat artwork is discovered");
        assert_eq!(scan_docs(&cfg).len(), 1, "flat docs are discovered");
    }

    #[test]
    fn scan_accepts_only_the_formats_the_core_can_open() {
        let root = scratch("formats");
        // image.rs accepts .chd, .iso and .bin/.cue; .img is not supported.
        for name in ["One.chd", "Two.iso", "Three.cue", "Four.bin", "Five.img"] {
            fs::write(root.join("games").join(name), b"x").unwrap();
        }
        let titles: Vec<String> = scan_games(&cfg_at(&root))
            .into_iter()
            .map(|game| game.title)
            .collect();
        assert_eq!(
            titles,
            vec!["Four", "One", "Three", "Two"],
            "only supported extensions become games"
        );
    }

    #[test]
    fn an_old_four_path_config_is_converted_on_disk_once() {
        let root = scratch("migrate-disk");
        let path = root.join("launcher.conf");
        fs::write(
            &path,
            format!(
                "games = {}\nbios = {}\nsaves = {}\nmedia = {}\ndocs = {}\nbios_file = panafz1.bin\n",
                root.join("games").display(),
                root.join("bios").display(),
                root.join("saves").display(),
                root.join("media").display(),
                root.join("docs").display(),
            ),
        )
        .unwrap();
        let cfg = Config::from_args_at(std::iter::empty(), &path).unwrap();
        assert_eq!(cfg.library_dir, Some(root.clone()));
        assert_eq!(cfg.bios_choice.as_deref(), Some("panafz1"));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(&format!("library = {}\n", root.display())));
        assert!(
            !text.contains("games ="),
            "old paths are gone after migration"
        );
        assert!(
            !text.contains("bios ="),
            "old paths are gone after migration"
        );

        // A second load is already migrated: no rewrite of the new setting.
        let again = Config::from_args_at(std::iter::empty(), &path).unwrap();
        assert_eq!(again.library_dir, Some(root));
        assert!(fs::read_to_string(&path).unwrap().contains("library = "));
    }

    #[test]
    fn scan_games_resolves_front_back_spine_and_disc_into_case_art() {
        let root = scratch("case-art-media");
        let games = root.join("games");
        let media = root.join("media");
        for set in ["box2d", "boxback", "spine", "discs"] {
            fs::create_dir_all(media.join(set)).unwrap();
        }
        fs::write(games.join("Killing Time (USA) (RE1).chd"), b"x").unwrap();
        fs::write(games.join("Unknown Title (USA).chd"), b"x").unwrap();
        fs::write(media.join("box2d").join("Killing Time (USA).png"), b"x").unwrap();
        fs::write(media.join("boxback").join("Killing Time (USA).png"), b"x").unwrap();
        fs::write(media.join("spine").join("Killing Time (USA).png"), b"x").unwrap();
        fs::write(media.join("discs").join("Killing Time (USA).png"), b"x").unwrap();

        let found = scan_games(&cfg_at(&root));
        assert_eq!(found.len(), 2);

        let kt = found
            .iter()
            .find(|g| g.title.contains("Killing Time"))
            .unwrap();
        let art = kt.case_art();
        assert_eq!(
            art.front.as_deref(),
            Some(media.join("box2d").join("Killing Time (USA).png").as_path())
        );
        assert_eq!(
            art.back.as_deref(),
            Some(
                media
                    .join("boxback")
                    .join("Killing Time (USA).png")
                    .as_path()
            )
        );
        assert_eq!(
            art.spine.as_deref(),
            Some(media.join("spine").join("Killing Time (USA).png").as_path())
        );
        assert_eq!(
            art.disc.as_deref(),
            Some(media.join("discs").join("Killing Time (USA).png").as_path())
        );
        assert_eq!(art.discs, 1);

        let unknown = found
            .iter()
            .find(|g| g.title.contains("Unknown Title"))
            .unwrap();
        let fallback_art = unknown.case_art();
        assert!(fallback_art.front.is_none());
        assert!(fallback_art.back.is_none());
        assert!(fallback_art.spine.is_none());
        assert!(fallback_art.disc.is_none());
    }

    #[test]
    fn cue_bin_pair_produces_one_game_and_media_skips_docs_and_texpacks() {
        let root = scratch("cue-bin-media");
        fs::create_dir_all(root.join("games")).unwrap();
        fs::create_dir_all(root.join("docs").join("manual")).unwrap();
        fs::create_dir_all(root.join("texpacks").join("roadrash")).unwrap();
        fs::create_dir_all(root.join("texpack-roadrash")).unwrap();
        fs::create_dir_all(root.join("media").join("box2d")).unwrap();

        fs::write(
            root.join("games").join("Sample.cue"),
            "FILE \"Sample.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n",
        )
        .unwrap();
        fs::write(root.join("games").join("Sample.bin"), b"not-bios-sized").unwrap();
        fs::write(root.join("docs").join("manual").join("page-01.png"), b"x").unwrap();
        fs::write(root.join("docs").join("manual").join("source.pdf"), b"x").unwrap();
        fs::write(
            root.join("texpacks").join("roadrash").join("deadbeef.png"),
            b"x",
        )
        .unwrap();
        fs::write(root.join("texpack-roadrash").join("cafebabe.png"), b"x").unwrap();
        fs::write(root.join("media").join("box2d").join("Sample.png"), b"x").unwrap();

        let mut cfg = Config::with_defaults();
        cfg.apply_library(root);
        let games = scan_games(&cfg);
        assert_eq!(games.len(), 1, "cue+bin pair must not duplicate the title");
        assert_eq!(games[0].title, "Sample");
        assert!(games[0].path.extension().is_some_and(|e| e == "cue"));
        assert_eq!(
            scan_media(&cfg).len(),
            1,
            "docs page scans and texpacks tiles must not count as box artwork"
        );
        assert_eq!(scan_docs(&cfg).len(), 1);
    }

    #[test]
    fn mixed_old_four_path_config_migrates_to_games_parent() {
        let root = scratch("migrate-mixed");
        let path = root.join("launcher.conf");
        let other = root.join("elsewhere").join("media");
        fs::write(
            &path,
            format!(
                "games = {}\nbios = {}\nmedia = {}\nsaves = {}\n",
                root.join("games").display(),
                root.join("bios").display(),
                other.display(),
                root.join("saves").display(),
            ),
        )
        .unwrap();
        let cfg = Config::from_args_at(std::iter::empty(), &path).unwrap();
        assert_eq!(cfg.library_dir, Some(root));
    }

    #[test]
    fn cue_bin_track_sized_like_bios_is_not_listed_as_bios() {
        let root = scratch("cue-bios-size");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("Homebrew.cue"),
            "FILE \"Homebrew.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n",
        )
        .unwrap();
        fs::write(root.join("Homebrew.bin"), vec![0u8; 512 * 1024]).unwrap();
        fs::write(root.join("panafz1.bin"), vec![0u8; 1_048_576]).unwrap();

        let mut cfg = Config::with_defaults();
        cfg.apply_library(root);
        let games = scan_games(&cfg);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "Homebrew");
        let bios = scan_bios(&cfg);
        assert_eq!(bios, vec!["panafz1".to_string()]);
    }

    /// Frame generation defaults to off and round-trips through `launcher.conf`.
    #[test]
    fn frame_generation_defaults_off_and_round_trips() {
        let root = scratch("framegen-cfg");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("launcher.conf");
        let mut cfg = Config::with_defaults();
        assert!(!cfg.frame_generation);
        cfg.overclock = 2;
        cfg.frame_generation = true;
        fs::write(&path, cfg.settings_text()).unwrap();
        let mut loaded = Config::with_defaults();
        assert!(loaded.load_settings_from(&path));
        assert_eq!(loaded.overclock, 2);
        assert!(loaded.frame_generation);
    }

    #[test]
    fn overdrive_round_trips_without_replacing_manual_settings() {
        let root = scratch("overdrive-cfg");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("launcher.conf");
        let mut cfg = Config::with_defaults();
        cfg.overclock = 1;
        for target in [Overdrive::Off, Overdrive::Fps30, Overdrive::Fps60] {
            cfg.overdrive = target;
            fs::write(&path, cfg.settings_text()).unwrap();
            let mut loaded = Config::with_defaults();
            assert!(loaded.load_settings_from(&path));
            assert_eq!(loaded.overdrive, target);
            assert_eq!(loaded.overclock, 1);
            assert_eq!(
                loaded.effective_overclock(),
                if target == Overdrive::Off { 1 } else { 2 }
            );
        }
    }
}
