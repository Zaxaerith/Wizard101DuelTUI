// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
};

use ratatui::style::Color;
use wdt_model::School;

use crate::theme::{rgb, school_name};

include!(concat!(env!("OUT_DIR"), "/embedded_sprites.rs"));

pub struct Raster {
    pub width: u16,
    pub height: u16,
    pixels: Vec<Option<Color>>,
}

impl Raster {
    pub fn pixel(&self, x: u16, y: u16) -> Option<Color> {
        (x < self.width && y < self.height)
            .then(|| self.pixels[usize::from(y) * usize::from(self.width) + usize::from(x)])
            .flatten()
    }
}

pub struct Sprite {
    original: bool,
    layers: BTreeMap<(u16, u16), Raster>,
}

impl Sprite {
    pub fn layer(&self, width: u16, height: u16) -> Option<&Raster> {
        self.layers.get(&(width, height))
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid .px v3 sprite")
}

pub fn parse_px3(text: &str) -> io::Result<Sprite> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .peekable();
    let mut source = None;
    let mut format = false;
    let mut palette = HashMap::new();
    for line in lines.by_ref() {
        if line == "---palette---" {
            break;
        }
        if line == "format: px3" {
            format = true;
        }
        if let Some(value) = line.strip_prefix("source: ") {
            source = Some(value);
        }
    }
    let original = match source {
        Some("original-wdt") => true,
        Some("adapted-w101") => false,
        _ => return Err(invalid()),
    };
    while let Some(line) = lines.next_if(|line| !line.starts_with("---")) {
        let (key, value) = line.split_once("=#").ok_or_else(invalid)?;
        let mut key = key.chars();
        let symbol = key.next().ok_or_else(invalid)?;
        if key.next().is_some() || symbol == '.' || value.len() != 6 || palette.len() == 24 {
            return Err(invalid());
        }
        let value = u32::from_str_radix(value, 16).map_err(|_| invalid())?;
        if palette.insert(symbol, rgb(value)).is_some() {
            return Err(invalid());
        }
    }
    let mut layers = BTreeMap::new();
    while let Some(line) = lines.next() {
        let (width, height) = line
            .strip_prefix("---")
            .and_then(|s| s.strip_suffix("---"))
            .and_then(|s| s.split_once('x'))
            .ok_or_else(invalid)?;
        let width: u16 = width.parse().map_err(|_| invalid())?;
        let height: u16 = height.parse().map_err(|_| invalid())?;
        if !matches!(
            (width, height),
            (32, 40) | (16, 20) | (240, 120) | (160, 90) | (96, 54)
        ) {
            return Err(invalid());
        }
        let mut pixels = Vec::with_capacity(usize::from(width) * usize::from(height));
        for _ in 0..height {
            let row = lines.next().ok_or_else(invalid)?;
            if row.chars().count() != usize::from(width) {
                return Err(invalid());
            }
            for pixel in row.chars() {
                pixels.push(if pixel == '.' {
                    None
                } else {
                    Some(*palette.get(&pixel).ok_or_else(invalid)?)
                });
            }
        }
        if layers
            .insert(
                (width, height),
                Raster {
                    width,
                    height,
                    pixels,
                },
            )
            .is_some()
        {
            return Err(invalid());
        }
    }
    if !format || layers.is_empty() {
        return Err(invalid());
    }
    Ok(Sprite { original, layers })
}

pub struct SpriteStore {
    roots: Vec<PathBuf>,
    original_only: bool,
    sprites: BTreeMap<String, Sprite>,
}

impl SpriteStore {
    pub fn new(assets_dir: Option<&Path>, original_only: bool) -> io::Result<Self> {
        let mut roots = vec![PathBuf::from("assets_override")];
        if let Some(dir) = assets_dir {
            let nested = dir.join("sprites");
            roots.push(if nested.is_dir() {
                nested
            } else {
                dir.to_owned()
            });
        }
        let mut store = Self {
            roots,
            original_only,
            sprites: BTreeMap::new(),
        };
        store.reload()?;
        Ok(store)
    }

    pub fn reload(&mut self) -> io::Result<()> {
        let mut loaded = BTreeMap::new();
        for &(name, text) in EMBEDDED_PX3 {
            self.insert(&mut loaded, name.to_owned(), text)?;
        }
        for root in &self.roots {
            if root.try_exists()? {
                self.load_dir(root, root, &mut loaded)?;
            }
        }
        self.sprites = loaded;
        Ok(())
    }

    fn insert(
        &self,
        loaded: &mut BTreeMap<String, Sprite>,
        key: String,
        text: &str,
    ) -> io::Result<()> {
        let sprite = parse_px3(text)
            .map_err(|error| io::Error::new(error.kind(), format!("{key}: {error}")))?;
        if !self.original_only || sprite.original {
            loaded.insert(key, sprite);
        }
        Ok(())
    }

    fn load_dir(
        &self,
        root: &Path,
        dir: &Path,
        loaded: &mut BTreeMap<String, Sprite>,
    ) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                self.load_dir(root, &path, loaded)?;
            } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "px") {
                let key = path
                    .strip_prefix(root)
                    .expect("asset relative to root")
                    .to_string_lossy()
                    .replace('\\', "/");
                self.insert(loaded, key, &fs::read_to_string(&path)?)?;
            }
        }
        Ok(())
    }

    pub fn get(&self, path: &str) -> Option<&Sprite> {
        self.sprites.get(path)
    }

    pub fn with_fallback(&self, path: &str, school: School, size: (u16, u16)) -> Option<&Raster> {
        self.get(path)
            .and_then(|sprite| sprite.layer(size.0, size.1))
            .or_else(|| {
                let school = if crate::theme::SCHOOLS.contains(&school) {
                    school_name(school)
                } else {
                    "Balance"
                };
                self.get(&format!(
                    "fallback/school_{}.px",
                    school.to_ascii_lowercase()
                ))
                .and_then(|sprite| sprite.layer(size.0, size.1))
            })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.sprites.keys().map(String::as_str)
    }
}
