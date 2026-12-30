use crate::*;

pub(crate) fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match &ev.key {
        Key::Command(ch) if !ev.mods.alt => {
            let ch = ch.to_ascii_lowercase();
            match (ch, ev.mods.shift) {
                ('r', false) => {
                    s.reload_album(tx);
                    return true;
                }
                ('w', false) => {
                    s.close_tab(s.active_tab, tx);
                    return true;
                }
                ('w', true) => {
                    s.close_current_window(tx);
                    return true;
                }
                ('t', false) => {
                    s.new_default_tab(tx);
                    return true;
                }
                ('t', true) => {
                    s.restore_closed_item(tx);
                    return true;
                }
                ('d', false) => {
                    s.duplicate_current_tab(tx);
                    return true;
                }
                _ => {}
            }
        }
        Key::Left
            if ev.mods.alt && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.shift && !ev.mods.logo =>
        {
            s.navigate_history_back(tx);
            return true;
        }
        Key::Right
            if ev.mods.alt && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.shift && !ev.mods.logo =>
        {
            s.navigate_history_forward(tx);
            return true;
        }
        Key::BrowserBack => {
            s.navigate_history_back(tx);
            return true;
        }
        Key::BrowserForward => {
            s.navigate_history_forward(tx);
            return true;
        }
        _ => {}
    }
    if tx.text_focused() {
        return false;
    }
    match &ev.key {
        Key::Escape
            if s.settings_open
                || s.sort_open
                || s.filter_open
                || s.breadcrumb_menu.is_some() =>
        {
            if s.filter_resolution_open || s.filter_ratio_open {
                s.filter_resolution_open = false;
                s.filter_ratio_open = false;
            } else {
                s.settings_open = false;
                s.card_size_hover = false;
                s.sort_open = false;
                s.filter_open = false;
            }
            s.breadcrumb_menu = None;
            tx.instant();
            true
        }
        Key::Text(ch) if ch == "1" => {
            s.mode = LayoutMode::Justified;
            s.session_dirty = true;
            true
        }
        Key::Text(ch) if ch == "2" => {
            s.mode = LayoutMode::Masonry;
            s.session_dirty = true;
            true
        }
        Key::Text(ch) if ch == "d" => {
            s.toggle_debug();
            true
        }
        Key::Text(ch) if ch == "b" => {
            s.window_backdrop = match s.window_backdrop {
                WindowBackdrop::Mica => WindowBackdrop::Acrylic,
                WindowBackdrop::Acrylic => WindowBackdrop::None,
                WindowBackdrop::None => WindowBackdrop::Mica,
                other => {
                    let _ = other;
                    WindowBackdrop::Mica
                }
            };
            s.session_dirty = true;
            tx.set_window_backdrop(s.window_backdrop);
            true
        }
        _ => false,
    }
}
