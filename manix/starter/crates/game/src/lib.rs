//! Connects the rules to Godot nodes. Keep it thin: how game code reaches Godot is still being
//! decided (see docs-manix/core-plan.md in the manix repo), so only the rules crate is stable.

#[allow(unsafe_code, reason = "the entry point Godot calls must be declared unsafe")]
mod entry;
mod session;
