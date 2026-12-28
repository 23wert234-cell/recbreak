//! Input player (SPEC.md 15.1 "Determinism": recorded input is replayed).
//!
//! Recorded input is stored as RON so tests and the benchmark can commit it
//! to the repository. The player feeds one [`RecordedInput`] per tick; ticks
//! without a recorded entry get zero input.

use serde::{Deserialize, Serialize};

/// One recorded input frame. Game time is counted in ticks (1.6), so the
/// tick is a `u32`, never floating-point seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedInput {
    pub tick: u32,
    pub buttons: u32,
    pub mouse_x: i16,
    pub mouse_y: i16,
    /// Movement stick, -127..127 (3.2). Absent in old logs.
    #[serde(default)]
    pub move_x: i8,
    #[serde(default)]
    pub move_y: i8,
}

impl RecordedInput {
    /// Zero input: no buttons held, no mouse movement, no stick.
    pub fn zero(tick: u32) -> Self {
        Self {
            tick,
            buttons: 0,
            mouse_x: 0,
            mouse_y: 0,
            move_x: 0,
            move_y: 0,
        }
    }
}

/// A recorded input log, sorted by tick.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputLog {
    pub inputs: Vec<RecordedInput>,
}

impl InputLog {
    pub fn from_ron(text: &str) -> Result<Self, ron::de::SpannedError> {
        ron::from_str(text)
    }

    pub fn to_ron(&self) -> Result<String, ron::Error> {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
    }
}

/// Replays an [`InputLog`] tick by tick.
#[derive(Debug, Clone)]
pub struct InputPlayer {
    log: InputLog,
    index: usize,
}

impl InputPlayer {
    pub fn new(log: InputLog) -> Self {
        Self { log, index: 0 }
    }

    /// The input for `tick`: the recorded entry when the log has one for
    /// exactly that tick, zero input otherwise. The log is never rewound.
    pub fn input_for(&mut self, tick: u32) -> RecordedInput {
        while self.index < self.log.inputs.len() {
            let entry = self.log.inputs[self.index];
            if entry.tick > tick {
                break;
            }
            self.index += 1;
            if entry.tick == tick {
                return entry;
            }
        }
        RecordedInput::zero(tick)
    }
}
