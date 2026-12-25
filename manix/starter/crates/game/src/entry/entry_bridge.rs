use godot::init::{ExtensionLibrary, gdextension};

pub struct Entry;

#[gdextension]
unsafe impl ExtensionLibrary for Entry {}
