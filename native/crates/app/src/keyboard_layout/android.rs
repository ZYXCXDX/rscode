//! shortcut: the keyboard layout is not read on Android yet; keybindings resolve without a native mapping.

use serde_json::Value;

use super::KeyEvent;

pub fn current_key_event() -> Option<KeyEvent> {
    None
}

pub fn current_layout_info() -> Value {
    Value::Null
}

pub fn current_raw_mapping() -> Value {
    Value::Object(Default::default())
}
