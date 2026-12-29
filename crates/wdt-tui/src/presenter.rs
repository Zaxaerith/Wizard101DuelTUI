// SPDX-License-Identifier: GPL-3.0-only

use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    #[default]
    Normal,
    Fast,
    Instant,
}

impl Speed {
    pub fn next(self) -> Self {
        match self {
            Self::Normal => Self::Fast,
            Self::Fast => Self::Instant,
            Self::Instant => Self::Normal,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Normal => Self::Instant,
            Self::Fast => Self::Normal,
            Self::Instant => Self::Fast,
        }
    }

    fn duration(self) -> Duration {
        match self {
            Self::Normal => Duration::from_millis(220),
            Self::Fast => Duration::from_millis(70),
            Self::Instant => Duration::ZERO,
        }
    }
}

#[derive(Default)]
pub struct Presenter {
    pending: VecDeque<String>,
    visible: VecDeque<String>,
    deadline: Option<Instant>,
    pub scroll_back: usize,
}

impl Presenter {
    pub fn push(&mut self, lines: impl IntoIterator<Item = String>) {
        self.pending.extend(lines);
        self.scroll_back = 0;
    }

    pub fn advance(&mut self, now: Instant, speed: Speed) {
        while self.deadline.is_none_or(|deadline| deadline <= now) {
            let Some(line) = self.pending.pop_front() else {
                self.deadline = None;
                break;
            };
            if self.visible.len() == 160 {
                self.visible.pop_front();
            }
            self.visible.push_back(line);
            self.deadline = Some(now + speed.duration());
        }
    }

    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || self.deadline.is_some()
    }

    pub fn scroll_up(&mut self, amount: usize) {
        self.scroll_back = self
            .scroll_back
            .saturating_add(amount)
            .min(self.visible.len().saturating_sub(1));
    }

    pub fn scroll_down(&mut self, amount: usize) {
        self.scroll_back = self.scroll_back.saturating_sub(amount);
    }

    pub fn latest(&self) -> Option<&str> {
        self.visible.back().map(String::as_str)
    }

    pub fn lines(&self, count: usize) -> Vec<&str> {
        if count == 0 || self.visible.is_empty() {
            return Vec::new();
        }
        let end = self.visible.len().saturating_sub(self.scroll_back);
        let start = end.saturating_sub(count);
        self.visible
            .iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .map(String::as_str)
            .collect()
    }
}
