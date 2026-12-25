use super::{EventData, GoalData};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCore {
    goal: GoalData,
    taps: u32,
}

impl SessionCore {
    pub fn new(goal: GoalData) -> Self {
        Self { goal, taps: 0 }
    }

    pub fn taps(&self) -> u32 {
        self.taps
    }

    pub fn tap(&mut self) -> EventData {
        if self.taps >= self.goal.taps() {
            return EventData::IgnoredAfterTheEnd;
        }
        self.taps += 1;
        let taps = self.taps;
        if taps == self.goal.taps() {
            EventData::GoalReached { taps }
        } else {
            EventData::Counted { taps }
        }
    }
}
