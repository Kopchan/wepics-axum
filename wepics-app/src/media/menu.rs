use crate::*;

pub(crate) fn tag_is_attached(attached: &[String], name: &str) -> bool {
    attached.iter().any(|tag| tag.eq_ignore_ascii_case(name))
}


pub(crate) fn media_menu_capsules(menu: &MediaContextMenu, recent: &[String]) -> Vec<(String, bool)> {
    let mut capsules = Vec::new();
    for name in &menu.attached {
        capsules.push((name.clone(), true));
    }
    for name in recent.iter().take(RECENT_TAG_LIMIT) {
        if !tag_is_attached(&menu.attached, name)
            && !capsules
                .iter()
                .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
        {
            capsules.push((name.clone(), false));
        }
    }
    capsules
}


pub(crate) fn media_menu_dropdown(menu: &MediaContextMenu, raw_query: &str) -> (Vec<String>, Option<String>) {
    let query = raw_query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return (Vec::new(), None);
    }
    let mut matches: Vec<String> = menu
        .tags
        .iter()
        .filter(|tag| tag.name.to_ascii_lowercase().contains(&query))
        .map(|tag| tag.name.clone())
        .collect();
    matches.sort_by(|left, right| {
        let left_name = left.to_ascii_lowercase();
        let right_name = right.to_ascii_lowercase();
        let rank = |name: &str| {
            if name == query {
                0
            } else if name.starts_with(&query) {
                1
            } else {
                2
            }
        };
        rank(&left_name)
            .cmp(&rank(&right_name))
            .then_with(|| left_name.cmp(&right_name))
    });
    if matches.is_empty() {
        (Vec::new(), Some(query))
    } else {
        matches.retain(|name| !tag_is_attached(&menu.attached, name));
        matches.truncate(RECENT_TAG_LIMIT);
        (matches, None)
    }
}


pub(crate) fn media_menu_actions(menu: &MediaContextMenu) -> Vec<MediaMenuAction> {
    let mut actions = vec![
        MediaMenuAction::OpenWith,
        MediaMenuAction::ToggleHidden,
    ];
    if menu.item.album.is_some() {
        actions.push(MediaMenuAction::ExcludeAlbum);
    }
    actions.push(MediaMenuAction::RatingToggle);
    if menu.rating_open {
        actions.push(MediaMenuAction::RatingNone);
        for rating in &menu.ratings {
            actions.push(MediaMenuAction::Rating {
                id: rating.id,
                level: rating.level,
            });
        }
    }
    actions.push(MediaMenuAction::CopyFile);
    actions.push(MediaMenuAction::CopyPath);
    actions
}


pub(crate) fn media_tag_rows(capsules: &[(String, bool)], max_w: f32) -> Vec<Vec<(usize, f32)>> {
    let gap = 4.0_f32;
    let mut rows: Vec<Vec<(usize, f32)>> = Vec::new();
    let mut current: Vec<(usize, f32)> = Vec::new();
    let mut x = 0.0_f32;
    for (index, (name, _)) in capsules.iter().enumerate() {
        let width = approx_text_width(name, 10.5) + 16.0;
        if !current.is_empty() && x + gap + width > max_w {
            rows.push(std::mem::take(&mut current));
            x = 0.0;
        }
        if !current.is_empty() {
            x += gap;
        }
        current.push((index, x + width * 0.5));
        x += width;
    }
    if !current.is_empty() {
        rows.push(current);
    }
    rows
}


pub(crate) fn media_tag_row_target(rows: &[Vec<(usize, f32)>], index: usize, delta: isize) -> Option<usize> {
    let mut found = None;
    for (row_index, row) in rows.iter().enumerate() {
        if let Some((_, center)) = row.iter().find(|(item, _)| *item == index) {
            found = Some((row_index as isize + delta, *center));
            break;
        }
    }
    let (target_row, center) = found?;
    if target_row < 0 || target_row as usize >= rows.len() {
        return None;
    }
    rows[target_row as usize]
        .iter()
        .min_by(|(_, left), (_, right)| (left - center).abs().total_cmp(&(right - center).abs()))
        .map(|(item, _)| *item)
}


pub(crate) fn media_tag_capsule(
    name: String,
    attached: bool,
    selected: bool,
    key: String,
    dark: bool,
    accent: rune::Color,
    fg: rune::Color,
    _muted: rune::Color,
) -> El {
    let press_name = name.clone();
    smooth_interactive(
        row()
            .key(key)
            .role("button")
            .label(format!(
                "{} tag {name}",
                if attached { "Remove" } else { "Add" }
            ))
            .focusable(true)
            .hit()
            .h(24.0)
            .px(8.0)
            .center()
            .radius(6.0)
            .fill(if attached {
                if selected {
                    accent.brightness(1.12)
                } else {
                    accent
                }
            } else if selected {
                subtle_hover_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .hover_fill(if attached {
                accent.brightness(1.08)
            } else {
                subtle_hover_fill(dark)
            })
            .press_fill(if attached {
                accent.brightness(0.92)
            } else {
                subtle_press_fill(dark)
            })
            .border(
                if selected { 2.0 } else { 1.0 },
                if attached || selected {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.22)
                },
            )
            .shadow(
                if selected { 4.0 } else { 0.0 },
                if selected { 10.0 } else { 0.0 },
                if selected {
                    oklcha(0.0, 0.0, 0.0, 0.35)
                } else {
                    oklcha(0.0, 0.0, 0.0, 0.0)
                },
            )
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.toggle_media_tag(&press_name, tx))
            .child(
                text(name)
                    .font(TextStyle::new(10.5, if attached { 650.0 } else { 550.0 }))
                    .color(if attached { oklch(0.98, 0.0, 0.0) } else { fg }),
            ),
    )
}


pub(crate) fn context_action_button(
    key: impl Into<String>,
    label: impl Into<String>,
    hint: Option<String>,
    enabled: bool,
    selected: bool,
    accent: rune::Color,
    dark: bool,
    fg: rune::Color,
    muted: rune::Color,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let mut content = row().w_full().items_center().gap(8.0).child(
        text(label.clone())
            .font(TextStyle::new(11.5, 550.0))
            .color(if enabled { fg } else { muted }),
    );
    if let Some(hint) = hint {
        content = content
            .child(el().grow(1.0))
            .child(
                text(hint)
                    .max_w(170.0)
                    .truncate()
                    .font(TextStyle::new(10.0, 500.0))
                    .color(muted),
            );
    }
    smooth_interactive(
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .disabled(!enabled)
            .hit()
            .h(30.0)
            .w_full()
            .px(8.0)
            .radius(7.0)
            .fill(if selected {
                if dark {
                    oklcha(0.8, 0.0, 0.0, 0.16)
                } else {
                    oklcha(0.1, 0.0, 0.0, 0.10)
                }
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .hover_fill(if enabled {
                subtle_hover_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .press_fill(if enabled {
                subtle_press_fill(dark)
            } else {
                oklcha(0.5, 0.0, 0.0, 0.0)
            })
            .border(
                if selected { 1.5 } else { 1.0 },
                if selected {
                    accent
                } else {
                    oklcha(0.5, 0.0, 0.0, 0.0)
                },
            )
            .opacity(if enabled { 1.0 } else { 0.55 })
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if enabled {
                    on_press(s, tx);
                }
            })
            .child(content),
    )
}


pub(crate) fn media_context_menu(s: &AppState, dark: bool, accent: rune::Color) -> Option<El> {
    let menu = s.media_menu.as_ref()?;
    let fg = if dark {
        oklch(0.96, 0.003, 265.0)
    } else {
        oklch(0.16, 0.005, 265.0)
    };
    let muted = if dark {
        oklch(0.72, 0.008, 265.0)
    } else {
        oklch(0.44, 0.008, 265.0)
    };
    let green = if dark {
        oklch(0.76, 0.16, 145.0)
    } else {
        oklch(0.52, 0.16, 145.0)
    };
    let red = if dark {
        oklch(0.70, 0.19, 25.0)
    } else {
        oklch(0.52, 0.19, 25.0)
    };
    let panel_bg = menu_surface_bg(dark);
    let panel_border = menu_surface_border();
    let transparent = oklcha(0.5, 0.0, 0.0, 0.0);
    let divider = || el().w_full().h(1.0).fill(oklcha(0.5, 0.0, 0.0, 0.14));
    let actions = media_menu_actions(menu);
    let action_pos = |action: MediaMenuAction| actions.iter().position(|item| *item == action);
    let is_selected = |index: Option<usize>| {
        matches!(
            (menu.nav, index),
            (MediaMenuNav::Action(selected), Some(index)) if selected == index
        )
    };

    let mut content = col().w_full().gap(8.0);
    let mut dropdown_el: Option<El> = None;
    let tag_input = text_input(&s.media_tag_edit, TextStyle::new(11.5, 500.0))
        .key("media-tag-input")
        .label("Add or find tag")
        .single_line()
        .max_len(128)
        .w_full()
        .h(30.0)
        .px(8.0)
        .align_y(Align::Center)
        .radius(8.0)
        .color(fg)
        .caret(accent, accent.brightness(1.4))
        .placeholder("Add or find tag:", muted)
        .fill(transparent)
        .hover_fill(subtle_hover_fill(dark))
        .border(1.0, oklcha(0.5, 0.0, 0.0, 0.20))
        .hover_border(accent)
        .on_edit(|s: &mut AppState| &mut s.media_tag_edit)
        .on_input_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.media_menu_key(ev, tx))
        .on_input_change(|s: &mut AppState, tx: &mut Tx| {
            if let Some(menu) = s.media_menu.as_mut()
                && menu.nav != MediaMenuNav::Input
            {
                menu.nav = MediaMenuNav::Input;
            }
            tx.animated();
        })
        .on_focus_change(|s: &mut AppState, focused: bool, tx: &mut Tx| {
            if s.media_tag_focused != focused {
                s.media_tag_focused = focused;
                if !focused
                    && let Some(menu) = s.media_menu.as_mut()
                    && menu.nav != MediaMenuNav::Input
                {
                    menu.nav = MediaMenuNav::Input;
                }
                tx.animated();
            }
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit_media_tag_input(tx));
    content = content.child(tag_input);

    if menu.loading {
        content = content.child(
            text("Loading…")
                .font(TextStyle::new(10.5, 450.0))
                .color(muted),
        );
    } else {
        let query = s.media_tag_edit.text.clone();
        let query_empty = query.trim().is_empty();
        let (suggestions, create_new) = media_menu_dropdown(menu, &query);

        let recent_names = s.shared.recent_tags();
        let capsule_names = media_menu_capsules(menu, &recent_names);
        if !capsule_names.is_empty() {
            let mut tags_row = row().w_full().gap(4.0).flex_wrap();
            for (index, (name, attached)) in capsule_names.iter().enumerate() {
                let selected = matches!(menu.nav, MediaMenuNav::Tag(selected) if selected == index);
                tags_row = tags_row.child(media_tag_capsule(
                    name.clone(),
                    *attached,
                    selected,
                    format!(
                        "media-tag-capsule-{}-{}-{index}",
                        if *attached { "on" } else { "recent" },
                        name
                    ),
                    dark,
                    accent,
                    fg,
                    muted,
                ));
            }
            content = content.child(tags_row);
        }

        if s.media_tag_focused && !query_empty && (!suggestions.is_empty() || create_new.is_some())
        {
            let mut dropdown = col()
                .w(316.0)
                .gap(1.0)
                .padding(3.0)
                .radius(8.0)
                .backdrop_blur(18.0)
                .fill(menu_surface_bg(dark))
                .border(1.0, oklcha(0.5, 0.0, 0.0, 0.16))
                .shadow(10.0, 24.0, oklcha(0.0, 0.0, 0.0, 0.30));
            for (index, name) in suggestions.iter().enumerate() {
                let name = name.clone();
                let press_name = name.clone();
                let selected =
                    matches!(menu.nav, MediaMenuNav::Dropdown(selected) if selected == index);
                dropdown = dropdown.child(smooth_interactive(
                    row()
                        .key(format!("media-tag-suggestion-{index}-{name}"))
                        .role("button")
                        .label(format!("Add tag {name}"))
                        .focusable(true)
                        .hit()
                        .preserve_focus_on_press(true)
                        .w_full()
                        .h(26.0)
                        .px(7.0)
                        .items_center()
                        .gap(6.0)
                        .radius(5.0)
                        .fill(if selected {
                            subtle_hover_fill(dark)
                        } else {
                            transparent
                        })
                        .hover_fill(subtle_hover_fill(dark))
                        .press_fill(subtle_press_fill(dark))
                        .border(
                            if selected { 1.5 } else { 1.0 },
                            if selected { accent } else { transparent },
                        )
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.choose_media_tag(&press_name, tx)
                        })
                        .child(text("+").font(TextStyle::new(11.0, 700.0)).color(muted))
                        .child(text(name).font(TextStyle::new(11.0, 550.0)).color(fg)),
                ));
            }
            if let Some(create) = &create_new {
                let name = create.clone();
                let press_name = name.clone();
                let selected = matches!(
                    menu.nav,
                    MediaMenuNav::Dropdown(selected) if selected == suggestions.len()
                );
                dropdown = dropdown.child(smooth_interactive(
                    row()
                        .key("media-tag-create")
                        .role("button")
                        .label(format!("Create tag {name}"))
                        .focusable(true)
                        .hit()
                        .preserve_focus_on_press(true)
                        .w_full()
                        .h(26.0)
                        .px(7.0)
                        .items_center()
                        .gap(6.0)
                        .radius(5.0)
                        .fill(if selected {
                            subtle_hover_fill(dark)
                        } else {
                            transparent
                        })
                        .hover_fill(subtle_hover_fill(dark))
                        .press_fill(subtle_press_fill(dark))
                        .border(
                            if selected { 1.5 } else { 1.0 },
                            if selected { accent } else { transparent },
                        )
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            s.choose_media_tag(&press_name, tx)
                        })
                        .child(text("+").font(TextStyle::new(11.0, 700.0)).color(green))
                        .child(
                            text(format!("Create “{name}”"))
                                .font(TextStyle::new(11.0, 600.0))
                                .color(fg),
                        ),
                ));
            }
            dropdown_el = Some(dropdown);
        }
    }

    if let Some(err) = &menu.error {
        content = content.child(
            text(err.clone())
                .max_w(300.0)
                .wrap()
                .font(TextStyle::new(10.5, 500.0))
                .color(red),
        );
    }

    content = content.child(divider());
    content = content.child(context_action_button(
        "media-action-open-with",
        "Open with…",
        None,
        true,
        is_selected(action_pos(MediaMenuAction::OpenWith)),
        accent,
        dark,
        fg,
        muted,
        |s: &mut AppState, tx: &mut Tx| s.media_menu_activate_action(MediaMenuAction::OpenWith, tx),
    ));
    content = content.child(context_action_button(
        "media-action-hide",
        if menu.item.hidden { "Unhide" } else { "Hide" },
        None,
        true,
        is_selected(action_pos(MediaMenuAction::ToggleHidden)),
        accent,
        dark,
        fg,
        muted,
        move |s: &mut AppState, tx: &mut Tx| {
            s.media_menu_activate_action(MediaMenuAction::ToggleHidden, tx)
        },
    ));

    if let Some(album) = menu.item.album.as_ref() {
        let album_label = album_display_label(None, &album.name, album.alias.as_deref(), &album.hash);
        content = content.child(context_action_button(
            "media-action-exclude-album",
            "Exclude album",
            Some(album_label),
            true,
            is_selected(action_pos(MediaMenuAction::ExcludeAlbum)),
            accent,
            dark,
            fg,
            muted,
            |s: &mut AppState, tx: &mut Tx| {
                s.media_menu_activate_action(MediaMenuAction::ExcludeAlbum, tx)
            },
        ));
    }

    let current_rating = menu.item.rating_level.and_then(|level| {
        menu.ratings
            .iter()
            .find(|rating| rating.level == level)
            .map(|rating| rating.code.clone())
    });
    let rating_label = match current_rating.as_deref() {
        Some(code) => format!("Age rating: {code}"),
        None => "Age rating".to_string(),
    };
    content = content.child(context_action_button(
        "media-action-rating",
        rating_label,
        Some(if menu.rating_open { "▾" } else { "▸" }.to_string()),
        true,
        is_selected(action_pos(MediaMenuAction::RatingToggle)),
        accent,
        dark,
        fg,
        muted,
        move |s: &mut AppState, tx: &mut Tx| {
            s.media_menu_activate_action(MediaMenuAction::RatingToggle, tx)
        },
    ));
    if menu.rating_open {
        let mut options = col().w_full().gap(1.0).pl(10.0);
        let current_level = menu.item.rating_level;
        options = options.child(context_action_button(
            "media-rating-none",
            format!("{} None", if current_level.is_none() { "✓" } else { " " }),
            None,
            true,
            is_selected(action_pos(MediaMenuAction::RatingNone)),
            accent,
            dark,
            fg,
            muted,
            |s: &mut AppState, tx: &mut Tx| {
                s.media_menu_activate_action(MediaMenuAction::RatingNone, tx)
            },
        ));
        for rating in &menu.ratings {
            let level = rating.level;
            let code = rating.code.clone();
            let name = rating.name.clone();
            let is_current = current_level == Some(level);
            let action = MediaMenuAction::Rating {
                id: rating.id,
                level,
            };
            options = options.child(context_action_button(
                format!("media-rating-{}", rating.id),
                format!("{} {} · {}", if is_current { "✓" } else { " " }, code, name),
                None,
                true,
                is_selected(action_pos(action)),
                accent,
                dark,
                if is_current { accent } else { fg },
                muted,
                move |s: &mut AppState, tx: &mut Tx| s.media_menu_activate_action(action, tx),
            ));
        }
        content = content.child(options);
    }

    let path_hint = s.media_local_path_hint(&menu.item);
    let can_use_path = s.http.backend.is_local() || path_hint.is_some();
    let copy_file_enabled = can_use_path && menu.item.size <= MAX_CLIPBOARD_FILE_BYTES;
    let too_large = menu.item.size > MAX_CLIPBOARD_FILE_BYTES;
    content = content.child(context_action_button(
        "media-action-copy-file",
        "Copy file to clipboard",
        Some(if too_large {
            "> 50 MiB".to_string()
        } else {
            format_media_bytes(menu.item.size)
        }),
        copy_file_enabled,
        is_selected(action_pos(MediaMenuAction::CopyFile)),
        accent,
        dark,
        fg,
        muted,
        |s: &mut AppState, tx: &mut Tx| s.media_menu_activate_action(MediaMenuAction::CopyFile, tx),
    ));
    content = content.child(context_action_button(
        "media-action-copy-path",
        "Copy path",
        None,
        can_use_path,
        is_selected(action_pos(MediaMenuAction::CopyPath)),
        accent,
        dark,
        fg,
        muted,
        |s: &mut AppState, tx: &mut Tx| s.media_menu_activate_action(MediaMenuAction::CopyPath, tx),
    ));

    let max_height = (s.viewport_h.get() - 96.0).clamp(220.0, 540.0);
    let mut panel = col()
        .key("media-context-menu")
        .transition(Transition::offset(0.0, -6.0).combined(Transition::opacity()))
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_OUT),
        )
        .w(336.0)
        .shrink()
        .min_h(0.0)
        .radius(14.0)
        .backdrop_blur(18.0)
        .fill(panel_bg)
        .border(1.0, panel_border)
        .shadow(12.0, 30.0, oklcha(0.0, 0.0, 0.0, 0.35))
        .child(
            col()
                .key("media-context-menu-scroll")
                .w_full()
                .max_h(max_height)
                .shrink()
                .min_h(0.0)
                .padding(10.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(content),
        );
    if let Some(dropdown) = dropdown_el {
        panel = panel.child(
            menu_transition(dropdown.key("media-tag-dropdown").anchored(
                "media-tag-input",
                Side::Bottom,
                Align::Start,
                4.0,
            )),
        );
    }
    panel = match &menu.anchor {
        MenuAnchor::Point(x, y) => {
            panel.anchored_rect_fit([*x, *y, 0.0, 0.0], Side::Bottom, Align::Start, 4.0)
        }
        MenuAnchor::Card(key) => panel.anchored_fit(key.clone(), Side::Bottom, Align::End, 6.0),
    };
    Some(
        panel
            .anchored_margin(8.0)
            .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.close_media_menu(tx)),
    )
}

impl AppState {
    pub(crate) fn close_media_menu(&mut self, tx: &mut Tx) {
        if self.media_menu.take().is_some() {
            tx.animated();
        }
    }

    pub(crate) fn media_menu_activate_action(&mut self, action: MediaMenuAction, tx: &mut Tx) {
        match action {
            MediaMenuAction::OpenWith => self.open_media_with(tx),
            MediaMenuAction::ToggleHidden => {
                let hidden = !self
                    .media_menu
                    .as_ref()
                    .is_some_and(|menu| menu.item.hidden);
                self.set_media_hidden(hidden, tx);
            }
            MediaMenuAction::ExcludeAlbum => {
                let Some(album) = self
                    .media_menu
                    .as_ref()
                    .and_then(|menu| menu.item.album.clone())
                else {
                    return;
                };
                let label = album_display_label(None, &album.name, album.alias.as_deref(), &album.hash);
                self.media_menu = None;
                self.filters.add_album_exclusion(&album.hash, &label);
                self.status = format!("Excluded album: {label}");
                self.apply_filter_change(tx);
            }
            MediaMenuAction::RatingToggle => {
                if let Some(menu) = self.media_menu.as_mut() {
                    menu.rating_open = !menu.rating_open;
                }
                tx.instant();
            }
            MediaMenuAction::RatingNone => self.set_media_rating(None, tx),
            MediaMenuAction::Rating { level, .. } => self.set_media_rating(Some(level), tx),
            MediaMenuAction::CopyFile => self.copy_media_file(tx),
            MediaMenuAction::CopyPath => self.copy_media_path(tx),
        }
    }

    pub(crate) fn media_menu_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
            return false;
        }
        if matches!(ev.key, Key::Text(_) | Key::Backspace | Key::Delete) {
            if let Some(menu) = self.media_menu.as_mut()
                && menu.nav != MediaMenuNav::Input
            {
                menu.nav = MediaMenuNav::Input;
                tx.instant();
            }
            return false;
        }
        let Some(menu) = self.media_menu.as_ref() else {
            return false;
        };
        let query_text = self.media_tag_edit.text.clone();
        if !query_text.trim().is_empty() {
            let (suggestions, create_new) = media_menu_dropdown(menu, &query_text);
            let mut items = suggestions;
            if let Some(create) = create_new {
                items.push(create);
            }
            if items.is_empty() {
                return false;
            }
            let nav = match menu.nav {
                MediaMenuNav::Dropdown(index) if index < items.len() => {
                    MediaMenuNav::Dropdown(index)
                }
                _ => MediaMenuNav::Input,
            };
            let mut next_nav: Option<MediaMenuNav> = None;
            let mut choose: Option<String> = None;
            let mut consume = false;
            match &ev.key {
                Key::Down => {
                    consume = true;
                    next_nav = Some(match nav {
                        MediaMenuNav::Dropdown(index) => {
                            MediaMenuNav::Dropdown((index + 1).min(items.len() - 1))
                        }
                        _ => MediaMenuNav::Dropdown(0),
                    });
                }
                Key::Up => {
                    if let MediaMenuNav::Dropdown(index) = nav {
                        next_nav = Some(if index > 0 {
                            MediaMenuNav::Dropdown(index - 1)
                        } else {
                            MediaMenuNav::Input
                        });
                        consume = true;
                    }
                }
                Key::Enter => {
                    if let MediaMenuNav::Dropdown(index) = nav
                        && let Some(name) = items.get(index)
                    {
                        choose = Some(name.clone());
                        consume = true;
                    }
                }
                Key::Escape => {
                    if matches!(nav, MediaMenuNav::Dropdown(_)) {
                        next_nav = Some(MediaMenuNav::Input);
                        consume = true;
                    }
                }
                _ => {}
            }
            if let Some(menu) = self.media_menu.as_mut()
                && let Some(next) = next_nav
                && menu.nav != next
            {
                menu.nav = next;
                tx.instant();
            }
            if let Some(name) = choose {
                self.choose_media_tag(&name, tx);
                return true;
            }
            return consume;
        }
        let recent = self.shared.recent_tags();
        let capsules = media_menu_capsules(menu, &recent);
        let actions = media_menu_actions(menu);
        let rows = media_tag_rows(&capsules, 316.0);
        let nav = match menu.nav {
            MediaMenuNav::Tag(index) if index < capsules.len() => MediaMenuNav::Tag(index),
            MediaMenuNav::Action(index) if index < actions.len() => MediaMenuNav::Action(index),
            MediaMenuNav::Input => MediaMenuNav::Input,
            _ => MediaMenuNav::Input,
        };
        let mut next_nav: Option<MediaMenuNav> = None;
        let mut set_rating_open: Option<bool> = None;
        let mut activate_tag: Option<String> = None;
        let mut activate_action: Option<MediaMenuAction> = None;
        let mut consume = false;

        match &ev.key {
            Key::Down => {
                consume = true;
                let target = match nav {
                    MediaMenuNav::Input => {
                        if !capsules.is_empty() {
                            MediaMenuNav::Tag(0)
                        } else if !actions.is_empty() {
                            MediaMenuNav::Action(0)
                        } else {
                            MediaMenuNav::Input
                        }
                    }
                    MediaMenuNav::Tag(index) => match media_tag_row_target(&rows, index, 1) {
                        Some(next) => MediaMenuNav::Tag(next),
                        None if !actions.is_empty() => MediaMenuNav::Action(0),
                        None => MediaMenuNav::Input,
                    },
                    MediaMenuNav::Action(index) => {
                        if index + 1 < actions.len() {
                            MediaMenuNav::Action(index + 1)
                        } else {
                            MediaMenuNav::Input
                        }
                    }
                    MediaMenuNav::Dropdown(_) => MediaMenuNav::Input,
                };
                next_nav = Some(target);
            }
            Key::Up => {
                consume = true;
                let target = match nav {
                    MediaMenuNav::Input => {
                        if !actions.is_empty() {
                            MediaMenuNav::Action(actions.len() - 1)
                        } else if !capsules.is_empty() {
                            MediaMenuNav::Tag(capsules.len() - 1)
                        } else {
                            MediaMenuNav::Input
                        }
                    }
                    MediaMenuNav::Tag(index) => match media_tag_row_target(&rows, index, -1) {
                        Some(previous) => MediaMenuNav::Tag(previous),
                        None => MediaMenuNav::Input,
                    },
                    MediaMenuNav::Action(index) => {
                        if index > 0 {
                            MediaMenuNav::Action(index - 1)
                        } else if !capsules.is_empty() {
                            MediaMenuNav::Tag(capsules.len() - 1)
                        } else {
                            MediaMenuNav::Input
                        }
                    }
                    MediaMenuNav::Dropdown(_) => MediaMenuNav::Input,
                };
                next_nav = Some(target);
            }
            Key::Left => match nav {
                MediaMenuNav::Tag(index) => {
                    if !capsules.is_empty() {
                        let previous = (index + capsules.len() - 1) % capsules.len();
                        next_nav = Some(MediaMenuNav::Tag(previous));
                    } else {
                        next_nav = Some(MediaMenuNav::Input);
                    }
                    consume = true;
                }
                MediaMenuNav::Action(index) => {
                    if let Some(action) = actions.get(index).copied() {
                        match action {
                            MediaMenuAction::RatingToggle if menu.rating_open => {
                                set_rating_open = Some(false);
                                consume = true;
                            }
                            MediaMenuAction::RatingNone | MediaMenuAction::Rating { .. } => {
                                set_rating_open = Some(false);
                                if let Some(parent) = actions
                                    .iter()
                                    .position(|item| *item == MediaMenuAction::RatingToggle)
                                {
                                    next_nav = Some(MediaMenuNav::Action(parent));
                                }
                                consume = true;
                            }
                            _ => {}
                        }
                    }
                }
                MediaMenuNav::Input | MediaMenuNav::Dropdown(_) => {}
            },
            Key::Right => match nav {
                MediaMenuNav::Tag(index) => {
                    if !capsules.is_empty() {
                        let next = (index + 1) % capsules.len();
                        next_nav = Some(MediaMenuNav::Tag(next));
                    } else {
                        next_nav = Some(MediaMenuNav::Input);
                    }
                    consume = true;
                }
                MediaMenuNav::Action(index) => {
                    if matches!(actions.get(index), Some(MediaMenuAction::RatingToggle))
                        && !menu.rating_open
                    {
                        set_rating_open = Some(true);
                        consume = true;
                    }
                }
                MediaMenuNav::Input | MediaMenuNav::Dropdown(_) => {}
            },
            Key::Enter => match nav {
                MediaMenuNav::Input | MediaMenuNav::Dropdown(_) => {}
                MediaMenuNav::Tag(index) => {
                    if let Some((name, _)) = capsules.get(index) {
                        activate_tag = Some(name.clone());
                        consume = true;
                    }
                }
                MediaMenuNav::Action(index) => {
                    if let Some(action) = actions.get(index).copied() {
                        activate_action = Some(action);
                        consume = true;
                    }
                }
            },
            Key::Escape => {
                if nav != MediaMenuNav::Input {
                    next_nav = Some(MediaMenuNav::Input);
                    consume = true;
                }
            }
            _ => {}
        }

        let mut changed = false;
        if let Some(menu) = self.media_menu.as_mut() {
            if let Some(open) = set_rating_open
                && menu.rating_open != open
            {
                menu.rating_open = open;
                changed = true;
            }
            if let Some(next) = next_nav
                && menu.nav != next
            {
                menu.nav = next;
                changed = true;
            }
        }
        if changed {
            tx.instant();
        }
        if let Some(name) = activate_tag {
            self.toggle_media_tag(&name, tx);
            return true;
        }
        if let Some(action) = activate_action {
            self.media_menu_activate_action(action, tx);
            return true;
        }
        consume
    }

    pub(crate) fn open_media_menu(&mut self, idx: usize, anchor: MenuAnchor, tx: &mut Tx) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        let sign_album = self.sign_album(&item);
        let item_key = item.key(&self.album);
        self.media_menu_counter = self.media_menu_counter.wrapping_add(1).max(1);
        let id = self.media_menu_counter;
        let tab_id = self.active_tab_id;
        let epoch = self.media_epoch;
        let media_hash = item.hash.clone();
        self.media_tag_edit = TextEdit::new("");
        self.media_tag_focused = false;
        self.media_menu = Some(MediaContextMenu {
            tab_id,
            epoch,
            id,
            seq: 0,
            item_key,
            sign_album: sign_album.clone(),
            item,
            anchor,
            loading: true,
            error: None,
            attached: Vec::new(),
            tags: Vec::new(),
            ratings: Vec::new(),
            rating_open: false,
            nav: MediaMenuNav::Input,
        });
        self.sort_open = false;
        self.filter_open = false;
        self.filter_resolution_open = false;
        self.filter_ratio_open = false;
        self.settings_open = false;
        self.breadcrumb_menu = None;
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::MediaMenu {
                tab_id,
                epoch,
                menu_id: id,
                seq: 0,
                sign_album,
                media_hash,
            });
        }
        tx.focus_when_shown("media-tag-input", false);
        tx.animated();
    }

    pub(crate) fn apply_media_menu_result(
        &mut self,
        menu_id: u64,
        seq: u64,
        result: Result<MediaMenuInfo, String>,
        attached_tag: Option<String>,
        tx: &mut Tx,
    ) {
        let Some(menu) = self.media_menu.as_mut() else {
            return;
        };
        if menu.id != menu_id || menu.seq != seq {
            return;
        }
        menu.loading = false;
        match result {
            Ok(info) => {
                menu.attached = info.attached;
                menu.item.tags = menu.attached.clone();
                let attached_names = menu.attached.clone();
                let item_key = menu.item_key.clone();
                for item in &mut self.items {
                    if item.key(&self.album) == item_key {
                        item.tags = menu.attached.clone();
                        break;
                    }
                }
                menu.tags = info.tags;
                menu.ratings = info.ratings;
                menu.error = None;
                if let Some(tag) = attached_tag
                    && attached_names
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(&tag))
                {
                    self.shared.push_recent_tag(&tag);
                }
                self.layout_items = usize::MAX;
            }
            Err(err) => {
                menu.error = Some(err);
            }
        }
        tx.instant();
    }

    pub(crate) fn toggle_media_tag(&mut self, name: &str, tx: &mut Tx) {
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return;
        }
        let Some(menu) = self.media_menu.as_mut() else {
            return;
        };
        let attached = menu
            .attached
            .iter()
            .any(|tag| tag.eq_ignore_ascii_case(&name));
        let desired = !attached;
        menu.seq = menu.seq.wrapping_add(1);
        let seq = menu.seq;
        menu.error = None;
        let job = Job::MediaTagSet {
            tab_id: menu.tab_id,
            epoch: menu.epoch,
            menu_id: menu.id,
            seq,
            sign_album: menu.sign_album.clone(),
            media_hash: menu.item.hash.clone(),
            tag: name,
            attached: desired,
        };
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(job);
        }
        tx.instant();
    }

    pub(crate) fn choose_media_tag(&mut self, name: &str, tx: &mut Tx) {
        self.media_tag_edit.text.clear();
        self.media_tag_edit.set_caret(0);
        self.media_tag_focused = false;
        tx.blur();
        self.toggle_media_tag(name, tx);
    }

    pub(crate) fn submit_media_tag_input(&mut self, tx: &mut Tx) {
        let name = self.media_tag_edit.text.trim().to_ascii_lowercase();
        if name.is_empty() {
            return;
        }
        self.choose_media_tag(&name, tx);
    }

    pub(crate) fn send_media_update(
        &mut self,
        hidden: Option<bool>,
        rating_level: Option<Option<i64>>,
        tx: &mut Tx,
    ) {
        let Some(menu) = self.media_menu.as_mut() else {
            return;
        };
        menu.error = None;
        let job = Job::MediaUpdate {
            tab_id: menu.tab_id,
            epoch: menu.epoch,
            sign_album: menu.sign_album.clone(),
            media_hash: menu.item.hash.clone(),
            item_key: menu.item_key.clone(),
            hidden,
            rating_level,
        };
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(job);
        }
        tx.instant();
    }

    pub(crate) fn apply_media_update(
        &mut self,
        tab_id: u64,
        epoch: u64,
        item_key: String,
        result: Result<MediaItem, String>,
        tx: &mut Tx,
    ) {
        if self.active_tab_id != tab_id || self.media_epoch != epoch {
            return;
        }
        match result {
            Ok(updated) => {
                let mut found = false;
                let mut rating_hidden = false;
                for item in &mut self.items {
                    if item.key(&self.album) == item_key {
                        item.hidden = updated.hidden;
                        item.rating_level = updated.rating_level;
                        item.sign = updated.sign.clone();
                        item.exp = updated.exp;
                        let effective = item
                            .rating_level
                            .or_else(|| item.album.as_ref().and_then(|album| album.rating_level))
                            .or(self.album_rating_level);
                        rating_hidden = self.filters.policy_for_level(&self.ratings, effective)
                            == RatingPolicy::Hide;
                        found = true;
                        break;
                    }
                }
                if let Some(menu) = self.media_menu.as_mut()
                    && menu.item_key == item_key
                {
                    menu.item.hidden = updated.hidden;
                    menu.item.rating_level = updated.rating_level;
                    menu.item.sign = updated.sign.clone();
                    menu.item.exp = updated.exp;
                }
                let should_remove = (updated.hidden && !self.show_hidden) || rating_hidden;
                if found && should_remove {
                    if let Some(pos) = self
                        .items
                        .iter()
                        .position(|item| item.key(&self.album) == item_key)
                    {
                        self.items.remove(pos);
                        self.total = (self.total - 1).max(0);
                    }
                }
                self.layout_items = usize::MAX;
                self.media_menu = None;
                if should_remove {
                    self.request_refresh_all(tx, RefreshReason::IndexChanged);
                }
                tx.instant();
            }
            Err(err) => {
                let current_menu = self
                    .media_menu
                    .as_mut()
                    .filter(|menu| menu.item_key == item_key);
                if let Some(menu) = current_menu {
                    menu.error = Some(err);
                } else {
                    tracing::warn!(
                        target: "core",
                        item = %item_key,
                        error = %err,
                        "media update failed"
                    );
                    self.status = format!("Media update failed: {err}");
                }
                tx.instant();
            }
        }
    }

    pub(crate) fn open_media_with(&mut self, tx: &mut Tx) {
        let Some(menu) = self.media_menu.take() else {
            return;
        };
        let path_hint = if self.http.backend.is_local() {
            self.media_local_path_hint(&menu.item)
        } else {
            None
        };
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::OpenMediaWith {
                sign_album: menu.sign_album,
                media_hash: menu.item.hash,
                path_hint,
            });
        }
        tx.instant();
    }

    pub(crate) fn copy_media_file(&mut self, tx: &mut Tx) {
        let Some(menu) = self.media_menu.take() else {
            return;
        };
        let path_hint = self.media_local_path_hint(&menu.item);
        if menu.item.size > MAX_CLIPBOARD_FILE_BYTES {
            self.status = "File is larger than 50 MiB".to_string();
            tx.instant();
            return;
        }
        if !self.http.backend.is_local() && path_hint.is_none() {
            self.status = "File path is unavailable".to_string();
            tx.instant();
            return;
        }
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::CopyMediaFile {
                sign_album: menu.sign_album,
                media_hash: menu.item.hash,
                path_hint,
            });
        }
        tx.instant();
    }

    pub(crate) fn copy_media_path(&mut self, tx: &mut Tx) {
        let Some(menu) = self.media_menu.take() else {
            return;
        };
        let path_hint = self.media_local_path_hint(&menu.item);
        if !self.http.backend.is_local() && path_hint.is_none() {
            self.status = "File path is unavailable".to_string();
            tx.instant();
            return;
        }
        if let Some(tx_jobs) = &self.job_tx {
            let _ = tx_jobs.send(Job::CopyMediaPath {
                sign_album: menu.sign_album,
                media_hash: menu.item.hash,
                path_hint,
            });
        }
        tx.instant();
    }

    pub(crate) fn set_media_hidden(&mut self, hidden: bool, tx: &mut Tx) {
        self.send_media_update(Some(hidden), None, tx);
    }

    pub(crate) fn set_media_rating(&mut self, rating_level: Option<i64>, tx: &mut Tx) {
        self.send_media_update(None, Some(rating_level), tx);
    }

    pub(crate) fn media_local_path_hint(&self, item: &MediaItem) -> Option<PathBuf> {
        let album_dir = item
            .album
            .as_ref()
            .and_then(|album| album.path.as_deref())
            .or(self.album_path.as_deref())?
            .trim();
        if album_dir.is_empty() {
            return None;
        }
        let file_name = item.file_name()?;
        Some(PathBuf::from(album_dir).join(file_name))
    }
}
