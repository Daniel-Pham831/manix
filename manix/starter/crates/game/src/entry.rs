use godot::init::{ExtensionLibrary, gdextension};

struct GameExtension;

#[gdextension]
unsafe impl ExtensionLibrary for GameExtension {}
