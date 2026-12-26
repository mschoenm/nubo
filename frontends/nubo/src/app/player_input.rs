//! Keys, controller buttons and the on-screen buttons: picking a key or
//! button for an action in the settings, the app's shortcuts, moving through
//! the menus, and playing. The menus
//! take fixed keys and buttons, whatever the player bound (see
//! `input::menu_action` and `MenuButtons::action`).

use super::window_events::toggle_fullscreen;
use super::{App, GameMessage, Message};
use crate::input::{self, KeyInput};
use crate::touch_controls::HeldKeys;
use iced::Task;
use iced::keyboard::{self, Modifiers, key::Named};
use nubo_core::{ControllerButton, ControllerState, Key};
use nubo_frontend::controls::{Action, Device, KeyCode, PadButton};
use nubo_frontend::gamepads::ControllerEvent;
use nubo_frontend::haptics;
use nubo_frontend::save_states::Slot;

impl App {
    /// What the game sees of each controller: everything but the buttons
    /// held back because they were pressed in the menus.
    pub(super) fn controller_states_for_game(&self) -> Vec<ControllerState> {
        let controllers = &self.controller_states;
        controllers
            .ids()
            .iter()
            .zip(controllers.each())
            .map(|(&id, state)| self.menu_presses.hide_from(id, state))
            .collect()
    }

    /// Presses and lets go of Game Boy buttons so that `held` are the ones
    /// held on the screen, vibrating for new ones where the browser can.
    /// Nothing goes down unless the game runs with its
    /// on-screen buttons showing.
    pub(super) fn hold_touch_keys(&mut self, held: HeldKeys) {
        let held = if self.uses_touch && self.is_running() {
            held
        } else {
            HeldKeys::default()
        };
        let before = std::mem::replace(&mut self.touch_keys, held);
        if before.changes_to(held).any(|(_, pressed)| pressed) {
            haptics::press();
        }
        if let Some(game) = &mut self.game {
            for (key, pressed) in before.changes_to(held) {
                if pressed {
                    game.session.press(key);
                } else {
                    game.session.release(key);
                }
            }
        }
    }

    /// Lets go of the on-screen buttons once the game stops running or they
    /// no longer show, since they won't hear the fingers lift, and takes away
    /// what lies over them for an iPhone to vibrate.
    pub(super) fn let_go_of_hidden_buttons(&mut self) {
        self.hold_touch_keys(self.touch_keys);
        if !(self.uses_touch && self.is_running()) {
            haptics::cover(&[]);
        }
    }

    /// Whether the settings or a dialog cover the game, so shortcuts that
    /// pause, restart, save or rewind it wait until they close.
    fn covers_game(&self) -> bool {
        self.settings_tab.is_some() || self.dialog.is_some()
    }

    /// The modifiers the shortcuts see. While the game runs and Ctrl plays
    /// a Game Boy button, Ctrl doesn't count, so holding it (to run with B,
    /// say) neither drops the other keys nor turns them into shortcuts such
    /// as Ctrl+R. The modifiers don't say which Ctrl is held, so either
    /// one being bound is enough. On macOS the command key is ⌘, and Ctrl
    /// stays as it is.
    fn shortcut_modifiers(&self, modifiers: Modifiers) -> Modifiers {
        let ctrl_plays = [KeyCode::ControlLeft, KeyCode::ControlRight]
            .into_iter()
            .filter_map(|key| self.settings.shared.controls.keyboard.action(key))
            .any(|action| action.game_boy_key().is_some());
        if cfg!(not(target_os = "macos")) && ctrl_plays && self.is_running() {
            modifiers.difference(Modifiers::CTRL)
        } else {
            modifiers
        }
    }

    /// Handles a key going down or up: picking a key in the settings, the
    /// fixed shortcuts (pausing and restarting the game wait while the
    /// settings or a dialog cover it), the fixed keys that move through the
    /// menus, and then the player's controls. A window that shows only the
    /// game (`--scale`) has no shortcuts. Ctrl bound to a Game Boy button
    /// doesn't count as a modifier while the game runs
    /// (`shortcut_modifiers`).
    pub(super) fn handle_key(&mut self, input: &KeyInput) -> Task<Message> {
        if input.pressed {
            self.uses_touch = false;
        }
        let modifiers = self.shortcut_modifiers(input.modifiers);
        if input.pressed && !input.repeat && self.screen_scale.is_none() {
            if let Some((device, action)) = self.capture {
                match input.key.as_ref() {
                    keyboard::Key::Named(Named::Escape) => self.capture = None,
                    keyboard::Key::Named(Named::Backspace) => {
                        self.capture = None;
                        self.change_controls(|controls| controls.clear(device, action));
                    }
                    _ => {
                        if device == Device::Keyboard
                            && let Some(key) = input.code
                        {
                            self.capture = None;
                            self.change_controls(|controls| {
                                controls.keyboard.bind(action, Some(key));
                            });
                        }
                    }
                }
                return Task::none();
            }

            #[cfg(not(target_arch = "wasm32"))]
            if self.scene_recorder.is_some()
                && modifiers.command()
                && input.key == keyboard::Key::Named(Named::F12)
            {
                return self.record_scene();
            }

            if let Some(message) = input::fixed_shortcut(&input.key, modifiers) {
                let acts_on_game = matches!(
                    message,
                    Message::Game(GameMessage::TogglePause | GameMessage::Reset)
                );
                if acts_on_game && self.covers_game() {
                    return Task::none();
                }
                return self.update(message);
            }
        }

        if input.pressed && modifiers.command() {
            return Task::none();
        }

        if input.pressed
            && self.screen_scale.is_none()
            && self.in_menus()
            && let Some(action) = input::menu_action(&input.key, modifiers)
        {
            // Holding a direction keeps moving, like in other apps.
            if input.repeat && !action.is_direction() {
                return Task::none();
            }
            return self.navigate(action, input.repeat);
        }

        let Some(action) = input
            .code
            .and_then(|key| self.settings.shared.controls.keyboard.action(key))
        else {
            return Task::none();
        };

        if input.repeat {
            return Task::none();
        }
        self.perform(action, input.pressed)
    }

    /// Handles news from the controllers: picking a button in the settings,
    /// the shortcuts on controller buttons, and passing the rest to the game.
    pub(super) fn handle_controller(&mut self, event: ControllerEvent) -> Task<Message> {
        match event {
            ControllerEvent::Connected(name) => {
                self.toasts.info(format!("{name} connected"));
                self.controllers.push(name);
                Task::none()
            }
            ControllerEvent::Disconnected(name) => {
                self.toasts.info(format!("{name} disconnected"));
                if let Some(index) = self.controllers.iter().position(|known| *known == name) {
                    self.controllers.remove(index);
                }
                Task::none()
            }
            ControllerEvent::Unavailable(error) => {
                self.toasts
                    .error(format!("Controllers can't be used: {error}"));
                Task::none()
            }
            ControllerEvent::Changed(controllers) => {
                let state = controllers.combined();
                let previous_states = std::mem::replace(&mut self.controller_states, controllers);
                let previous = std::mem::replace(&mut self.controller_state, state);
                let changed: Vec<(ControllerButton, bool)> = ControllerButton::ALL
                    .into_iter()
                    .filter(|&button| state.is_pressed(button) != previous.is_pressed(button))
                    .map(|button| (button, state.is_pressed(button)))
                    .collect();
                if changed.iter().any(|&(_, pressed)| pressed) {
                    self.uses_touch = false;
                }

                self.menu_presses.update(
                    &previous_states,
                    &self.controller_states,
                    self.in_menus(),
                );
                let states = self.controller_states_for_game();
                if let Some(game) = &mut self.game {
                    game.session.set_controller_states(states);
                }

                let menu_buttons = self.settings.shared.controls.menu_buttons;
                if let Some((device, action)) = self.capture {
                    let pressed = changed
                        .iter()
                        .find(|&&(_, pressed)| pressed)
                        .map(|&(button, _)| button);

                    match (device, pressed) {
                        (Device::Controller, Some(button)) => {
                            self.capture = None;
                            self.change_controls(|controls| {
                                controls.bind_button(action, PadButton(button));
                            });
                        }
                        // Waiting for a keyboard key: the controller's back
                        // button cancels, and its other buttons are ignored.
                        (Device::Keyboard, Some(button)) if button == menu_buttons.back() => {
                            self.capture = None;
                        }
                        _ => {}
                    }
                    return Task::none();
                }

                let mut tasks = Vec::new();

                // In the menus the fixed menu buttons only move through them,
                // whatever else they are bound to.
                let in_menus = self.in_menus();
                if in_menus {
                    let held_before: Vec<Key> = previous.stick_directions().collect();
                    let stick = state
                        .stick_directions()
                        .filter(|key| !held_before.contains(key))
                        .filter_map(Action::for_direction);
                    let buttons = changed
                        .iter()
                        .filter(|&&(_, pressed)| pressed)
                        .filter_map(|&(button, _)| menu_buttons.action(button));
                    let steps: Vec<Action> = stick.chain(buttons).collect();

                    for action in steps {
                        tasks.push(self.navigate(action, false));
                    }
                }

                let shortcuts: Vec<(Action, bool)> = changed
                    .into_iter()
                    .filter(|&(button, pressed)| {
                        !(pressed && in_menus && menu_buttons.action(button).is_some())
                    })
                    .filter_map(|(button, pressed)| {
                        let action = self
                            .settings
                            .shared
                            .controls
                            .controller
                            .action(PadButton(button))?;
                        action.game_boy_key().is_none().then_some((action, pressed))
                    })
                    .collect();

                for (action, pressed) in shortcuts {
                    tasks.push(self.perform(action, pressed));
                }
                Task::batch(tasks)
            }
        }
    }

    /// Moves through the menu on screen (a dialog, the settings window, the
    /// pause menu or the library) with a direction, picks with A or Start,
    /// and steps back with B. These come from the fixed menu keys and
    /// buttons, never from the player's bindings (see `input::menu_action`
    /// and `MenuButtons::action`). A fresh press past either end of a
    /// list wraps around to the other end, while `held`, a held key
    /// repeating, stops there (see `crate::selection`).
    fn navigate(&mut self, action: Action, held: bool) -> Task<Message> {
        if self.dialog.is_some() {
            return self.navigate_dialog(action, held);
        }
        if self.settings_tab.is_some() {
            return self.navigate_settings(action, held);
        }

        if self.game.is_some() {
            self.navigate_pause_menu(action, held)
        } else {
            self.navigate_library(action, held)
        }
    }

    /// Does what a key or controller button is bound to, as it goes down
    /// (`pressed`) or up. Game Boy buttons only go down while the game runs,
    /// and shortcuts other than fullscreen don't go down while the settings
    /// or a dialog are open, so trying out a button there doesn't save, load
    /// or rewind the game. Letting go always counts, so a shortcut held as
    /// they open still stops. A window that shows only the game (`--scale`)
    /// only plays it and fast forwards (no rewinding either), so nothing can
    /// come up over the game.
    fn perform(&mut self, action: Action, pressed: bool) -> Task<Message> {
        if let Some(key) = action.game_boy_key() {
            let running = self.is_running();
            if let Some(game) = &mut self.game {
                if !pressed {
                    game.session.release(key);
                } else if running {
                    game.session.press(key);
                }
            }
            return Task::none();
        }

        if pressed && action != Action::Fullscreen && self.covers_game() {
            return Task::none();
        }

        if action == Action::FastForward {
            if let Some(game) = &mut self.game {
                game.session.hold_fast_forward(pressed);
            }
            return Task::none();
        }

        if action == Action::Rewind {
            if self.screen_scale.is_none()
                && let Some(game) = &mut self.game
            {
                game.session.hold_rewind(pressed);
            }
            return Task::none();
        }

        if !pressed || self.screen_scale.is_some() {
            return Task::none();
        }

        match action {
            Action::PauseMenu => return self.update(GameMessage::TogglePause.into()),
            Action::QuickSave => self.save_state(Slot::Quick),
            Action::QuickLoad => self.load_state(Slot::Quick),
            Action::Fullscreen => return toggle_fullscreen(self),
            Action::Screenshot => self.take_screenshot(),
            _ => {}
        }

        Task::none()
    }
}
