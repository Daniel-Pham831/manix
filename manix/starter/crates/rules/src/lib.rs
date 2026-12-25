//! Game rules in plain Rust. No engine, no nodes, no time source: input goes in, events come out.
//!
//! This small tap counter only shows the pattern. Replace it with the real rules.

use std::num::NonZeroU32;

/// How many taps finish a session. Zero is impossible by construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Goal(NonZeroU32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidGoal(pub i64);

impl TryFrom<i64> for Goal {
    type Error = InvalidGoal;

    fn try_from(value: i64) -> Result<Self, InvalidGoal> {
        u32::try_from(value)
            .ok()
            .and_then(NonZeroU32::new)
            .map(Self)
            .ok_or(InvalidGoal(value))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Taps(u32);

impl Taps {
    pub fn get(self) -> u32 {
        self.0
    }
}

/// What the outside world must react to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Event {
    Counted(Taps),
    GoalReached(Taps),
    /// The session is over, so the tap changed nothing.
    Ignored,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    goal: Goal,
    taps: Taps,
}

impl Session {
    pub fn new(goal: Goal) -> Self {
        Self {
            goal,
            taps: Taps::default(),
        }
    }

    pub fn taps(&self) -> Taps {
        self.taps
    }

    pub fn tap(&mut self) -> Event {
        let goal = self.goal.0.get();
        if self.taps.0 >= goal {
            return Event::Ignored;
        }
        self.taps.0 += 1;
        if self.taps.0 == goal {
            Event::GoalReached(self.taps)
        } else {
            Event::Counted(self.taps)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaching_the_goal_ends_the_session() {
        let mut session = Session::new(Goal::try_from(2).unwrap());
        assert_eq!(session.tap(), Event::Counted(Taps(1)));
        assert_eq!(session.tap(), Event::GoalReached(Taps(2)));
        assert_eq!(session.tap(), Event::Ignored);
        assert_eq!(session.taps(), Taps(2));
    }

    #[test]
    fn impossible_goals_are_rejected() {
        for value in [0, -1, i64::MAX] {
            assert_eq!(Goal::try_from(value), Err(InvalidGoal(value)));
        }
    }
}
