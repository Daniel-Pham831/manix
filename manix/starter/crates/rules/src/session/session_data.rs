use std::num::NonZeroU32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoalData(NonZeroU32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidGoal(pub i64);

impl GoalData {
    pub fn taps(self) -> u32 {
        self.0.get()
    }
}

impl TryFrom<i64> for GoalData {
    type Error = InvalidGoal;

    fn try_from(value: i64) -> Result<Self, InvalidGoal> {
        let taps = u32::try_from(value).ok().and_then(NonZeroU32::new);
        taps.map(Self).ok_or(InvalidGoal(value))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum EventData {
    Counted { taps: u32 },
    GoalReached { taps: u32 },
    IgnoredAfterTheEnd,
}
