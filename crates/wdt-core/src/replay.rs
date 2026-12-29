// SPDX-License-Identifier: GPL-3.0-only

use crate::types::{ResolutionEvent, RoundPlan};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayRecord {
    pub schema_version: u8,
    pub plans: Vec<RoundPlan>,
    pub events: Vec<ResolutionEvent>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplayRecorder {
    pub record: ReplayRecord,
}

impl Default for ReplayRecord {
    fn default() -> Self {
        Self {
            schema_version: 1,
            plans: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl ReplayRecorder {
    pub fn new() -> Self {
        Self {
            record: ReplayRecord::default(),
        }
    }
    pub fn record_plan(&mut self, plan: RoundPlan) {
        self.record.plans.push(plan);
    }
    pub fn record_events(&mut self, events: impl IntoIterator<Item = ResolutionEvent>) {
        self.record.events.extend(events);
    }
    pub fn finish(self) -> ReplayRecord {
        self.record
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayPlayer {
    pub record: ReplayRecord,
    pub cursor: usize,
}

impl ReplayPlayer {
    pub fn new(record: ReplayRecord) -> Self {
        Self { record, cursor: 0 }
    }
    pub fn next_event(&mut self) -> Option<&ResolutionEvent> {
        let event = self.record.events.get(self.cursor)?;
        self.cursor += 1;
        Some(event)
    }
}
