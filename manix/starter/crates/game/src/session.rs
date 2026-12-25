use godot::classes::{INode, Node};
use godot::prelude::*;
use rules::{Event, Goal, InvalidGoal};

/// Holds one `rules::Session` and turns its events into signals.
#[derive(GodotClass)]
#[class(init, base = Node)]
pub struct Session {
    /// Taps needed to finish.
    #[export]
    #[init(val = 3)]
    goal: i64,
    /// Shown read-only in the inspector, where scene tests read it.
    #[var(no_set, usage_flags = [EDITOR, READ_ONLY])]
    taps: i64,
    rules: Option<rules::Session>,
    base: Base<Node>,
}

#[godot_api]
impl Session {
    #[signal]
    pub fn counted(taps: i64);

    #[signal]
    pub fn goal_reached(taps: i64);

    #[func]
    pub fn tap(&mut self) {
        let Some(rules) = &mut self.rules else { return };
        let event = rules.tap();
        self.taps = rules.taps().get().into();
        match event {
            Event::Counted(taps) => self.signals().counted().emit(i64::from(taps.get())),
            Event::GoalReached(taps) => self.signals().goal_reached().emit(i64::from(taps.get())),
            Event::Ignored => {}
        }
    }
}

#[godot_api]
impl INode for Session {
    fn ready(&mut self) {
        match Goal::try_from(self.goal) {
            Ok(goal) => self.rules = Some(rules::Session::new(goal)),
            Err(InvalidGoal(goal)) => godot_error!("Session.goal must be 1 or more, got {goal}"),
        }
    }
}
