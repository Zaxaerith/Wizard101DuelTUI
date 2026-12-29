// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::BTreeSet,
    env,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use wdt_model::{CareerState, DeckList};

use crate::{
    loc::DEFAULT_LANG, presenter::Speed, renderer::subpixel::RenderQuality, theme::ThemeId,
};

fn default_lang() -> String {
    DEFAULT_LANG.to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeId,
    pub speed: Speed,
    #[serde(default = "default_lang")]
    pub lang: String,
    #[serde(default)]
    pub render_quality: RenderQuality,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeId::default(),
            speed: Speed::default(),
            lang: default_lang(),
            render_quality: RenderQuality::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub completed_puzzles: BTreeSet<String>,
    pub completed_tutorials: BTreeSet<String>,
}

pub const SETTINGS: &str = "settings.json";
pub const CAREER: &str = "career.v1.json";
pub const PROGRESS: &str = "progress.v1.json";
pub const DECK: &str = "deck.v1.json";

pub struct Storage {
    root: PathBuf,
}

pub struct Loaded {
    pub settings: Settings,
    pub career: CareerState,
    pub progress: Progress,
    pub deck: Option<DeckList>,
    pub recovered: Vec<PathBuf>,
}

impl Storage {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn load(&self) -> io::Result<Loaded> {
        let (settings, a) = self.read(SETTINGS)?;
        let (career, b) = self.read(CAREER)?;
        let (progress, c) = self.read(PROGRESS)?;
        let (deck, d) = self.read(DECK)?;
        Ok(Loaded {
            settings: settings.unwrap_or_default(),
            career: career.unwrap_or_default(),
            progress: progress.unwrap_or_default(),
            deck,
            recovered: [a, b, c, d].into_iter().flatten().collect(),
        })
    }

    pub fn read<T: DeserializeOwned>(
        &self,
        relative: &str,
    ) -> io::Result<(Option<T>, Option<PathBuf>)> {
        let path = self.root.join(relative);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((None, None)),
            Err(error) => return Err(error),
        };
        if let Ok(value) = serde_json::from_slice(&bytes) {
            return Ok((Some(value), None));
        }
        let backup = path.with_extension(format!("corrupt.{}.json", timestamp()));
        fs::rename(path, &backup)?;
        Ok((None, Some(backup)))
    }

    pub fn write<T: Serialize>(&self, relative: &str, record: &T) -> io::Result<()> {
        let path = self.root.join(relative);
        let parent = path.parent().expect("save file has parent");
        let bytes = serde_json::to_vec_pretty(record).map_err(io::Error::other)?;
        fs::create_dir_all(parent)?;
        let temporary = parent.join(format!(".tmp.{}.{}", std::process::id(), timestamp()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, path)?;
            #[cfg(unix)]
            fs::File::open(parent)?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }

    pub fn save_replay<T: Serialize>(&self, record: &T) -> io::Result<String> {
        let name = format!("replays/match-{}-{}.json", std::process::id(), timestamp());
        self.write(&name, record)?;
        Ok(name)
    }

    pub fn replays(&self) -> io::Result<Vec<String>> {
        let dir = self.root.join("replays");
        let mut names = Vec::new();
        if dir.try_exists()? {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let name = entry.file_name();
                if entry.file_type()?.is_file()
                    && let Some(name) = name.to_str()
                    && name.ends_with(".json")
                    && !name.contains(".corrupt.")
                {
                    names.push(format!("replays/{name}"));
                }
            }
        }
        names.sort_unstable_by(|a, b| b.cmp(a));
        Ok(names)
    }
}

pub fn default_save_dir() -> PathBuf {
    #[cfg(windows)]
    let home = env::var_os("APPDATA");
    #[cfg(not(windows))]
    let home = env::var_os("XDG_DATA_HOME").or_else(|| {
        env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share").into_os_string())
    });
    home.map_or_else(
        || Path::new(".wdt-save").to_owned(),
        |h| PathBuf::from(h).join("wizard101-duel-tui"),
    )
}

pub fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after Unix epoch")
        .as_nanos()
}
