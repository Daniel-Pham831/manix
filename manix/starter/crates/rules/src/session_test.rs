use super::session_core::{EventData, GoalData, InvalidGoal, SessionCore};

#[test]
fn reaching_the_goal_ends_the_session() {
    let mut session = SessionCore::new(GoalData::try_from(2).unwrap());
    assert_eq!(session.tap(), EventData::Counted { taps: 1 });
    assert_eq!(session.tap(), EventData::GoalReached { taps: 2 });
    assert_eq!(session.tap(), EventData::IgnoredAfterTheEnd);
    assert_eq!(session.taps(), 2);
}

#[test]
fn impossible_goals_are_rejected() {
    for value in [0, -1, i64::MAX] {
        assert_eq!(GoalData::try_from(value), Err(InvalidGoal(value)));
    }
}
