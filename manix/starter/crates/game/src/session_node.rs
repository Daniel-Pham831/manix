use godot::classes::{INode, Node};
use godot::global::godot_error;
use godot::obj::{Base, WithUserSignals};
use godot::register::{GodotClass, godot_api};
use rules::session_core::{EventData, GoalData, InvalidGoal, SessionCore};

#[derive(GodotClass)]
#[class(init, base = Node, rename = Session)]
pub struct SessionNode {
    #[export]
    #[init(val = 3)]
    goal: i64,
    #[var(no_set, usage_flags = [EDITOR, READ_ONLY])]
    taps: i64,
    session: Option<SessionCore>,
    base: Base<Node>,
}

#[godot_api]
impl SessionNode {
    #[signal]
    pub fn counted(taps: i64);

    #[signal]
    pub fn goal_reached(taps: i64);

    #[func]
    pub fn tap(&mut self) {
        let Some(session) = &mut self.session else { return };
        let event = session.tap();
        self.taps = session.taps().into();
        match event {
            EventData::Counted { taps } => self.signals().counted().emit(i64::from(taps)),
            EventData::GoalReached { taps } => self.signals().goal_reached().emit(i64::from(taps)),
            EventData::IgnoredAfterTheEnd => {}
        }
    }
}

#[godot_api]
impl INode for SessionNode {
    fn ready(&mut self) {
        match GoalData::try_from(self.goal) {
            Ok(goal) => self.session = Some(SessionCore::new(goal)),
            Err(InvalidGoal(goal)) => godot_error!("Session.goal must be 1 or more, got {goal}"),
        }
    }
}
