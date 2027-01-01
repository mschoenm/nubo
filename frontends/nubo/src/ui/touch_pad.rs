//! The widget that shows a game with on-screen buttons around it, for
//! playing on a touchscreen. It follows each finger from where it comes
//! down until it lifts, so several buttons can be held at once, and reports
//! which Game Boy buttons are held whenever that changes. Where the buttons
//! are and what they press is in `touch_controls.rs`.

use crate::touch_controls::{
    BOTH_FACES_RADIUS, BOTH_PILLS_RADIUS, FACE_RADIUS, Group, HeldKeys, PILL, TouchLayout, centered,
};
use crate::ui::icons::{self, Icon};
use crate::ui::theme;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad, Renderer as _};
use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::{self, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay};
use iced::touch::{self, Finger};
use iced::{
    Element, Event, Fill, Font, Length, Pixels, Point, Rectangle, Renderer, Size, Theme, Vector,
    alignment, window,
};
use nubo_core::Key;
use nubo_frontend::haptics;

/// The D-pad's four ends: their key, the way they point (across and down)
/// and their arrow.
const ARMS: [(Key, (f32, f32), Icon); 4] = [
    (Key::Up, (0.0, -1.0), Icon::ChevronUp),
    (Key::Down, (0.0, 1.0), Icon::ChevronDown),
    (Key::Left, (-1.0, 0.0), Icon::ChevronLeft),
    (Key::Right, (1.0, 0.0), Icon::ChevronRight),
];

/// The room a label gets, more than any needs: with none given, Iced breaks
/// it into lines of one letter.
const LABEL_ROOM: Size = Size::new(200.0, 60.0);

/// A game's picture with on-screen buttons around it (see the module docs).
pub struct TouchPad<'a, Message> {
    picture: Element<'a, Message>,
    /// The picture's width divided by its height.
    aspect: f32,
    /// Whether the buttons press anything, which they don't while the game
    /// is paused.
    active: bool,
    on_change: fn(HeldKeys) -> Message,
    on_touch_elsewhere: Message,
}

/// Shows `picture`, `aspect` times as wide as it is high, with on-screen
/// buttons around it. While `active` they send `on_change` with every button
/// held whenever that changes; pausing forgets the fingers on them, so the
/// app has to let go of the buttons itself. A finger coming down anywhere
/// else sends `on_touch_elsewhere`.
pub fn touch_pad<'a, Message>(
    picture: Element<'a, Message>,
    aspect: f32,
    active: bool,
    on_change: fn(HeldKeys) -> Message,
    on_touch_elsewhere: Message,
) -> TouchPad<'a, Message> {
    TouchPad {
        picture,
        aspect,
        active,
        on_change,
        on_touch_elsewhere,
    }
}

/// The fingers on the buttons.
#[derive(Default)]
struct State {
    /// Each finger, the group of buttons it came down on and what it presses.
    fingers: Vec<(Finger, Group, HeldKeys)>,
}

impl State {
    /// Everything the fingers press together.
    fn held(&self) -> HeldKeys {
        self.fingers
            .iter()
            .fold(HeldKeys::default(), |held, &(_, _, keys)| held.and(keys))
    }

    /// Follows a finger that came down, moved or lifted. Returns whether it
    /// is one of those on the buttons.
    fn follow(&mut self, event: touch::Event, layout: &TouchLayout) -> bool {
        match event {
            touch::Event::FingerPressed { id, position } => {
                self.fingers.retain(|&(finger, ..)| finger != id);
                let Some(group) = layout.group_at(position) else {
                    return false;
                };
                self.fingers
                    .push((id, group, layout.keys_at(group, position)));
                true
            }
            touch::Event::FingerMoved { id, position } => {
                let Some((_, group, keys)) =
                    self.fingers.iter_mut().find(|(finger, ..)| *finger == id)
                else {
                    return false;
                };
                *keys = layout.keys_at(*group, position);
                true
            }
            touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. } => {
                let before = self.fingers.len();
                self.fingers.retain(|&(finger, ..)| finger != id);
                self.fingers.len() != before
            }
        }
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for TouchPad<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.picture)]
    }

    fn diff(&self, tree: &mut Tree) {
        if !self.active {
            tree.state.downcast_mut::<State>().fingers.clear();
        }
        tree.diff_children(&[&self.picture]);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.max();
        let area = Rectangle::with_size(size);
        let place = TouchLayout::new(area, self.aspect).picture;
        let picture = self.picture.as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &layout::Limits::new(Size::ZERO, place.size()),
        );
        layout::Node::with_children(size, vec![picture.move_to(place.position())])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.picture.as_widget_mut().operate(
            &mut tree.children[0],
            picture_layout(layout),
            renderer,
            operation,
        );
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if self.active && matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            cover_for_haptics(&TouchLayout::new(layout.bounds(), self.aspect));
        }
        if let Event::Touch(event) = *event
            && self.active
        {
            let state = tree.state.downcast_mut::<State>();
            let before = state.held();
            let on_buttons = state.follow(event, &TouchLayout::new(layout.bounds(), self.aspect));
            let held = state.held();

            if held != before {
                shell.publish((self.on_change)(held));
                shell.request_redraw();
            }
            if on_buttons {
                shell.capture_event();
                return;
            }
            if let touch::Event::FingerPressed { position, .. } = event
                && layout.bounds().contains(position)
            {
                shell.publish(self.on_touch_elsewhere.clone());
            }
        }

        self.picture.as_widget_mut().update(
            &mut tree.children[0],
            event,
            picture_layout(layout),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.picture.as_widget().mouse_interaction(
            &tree.children[0],
            picture_layout(layout),
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.picture.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            picture_layout(layout),
            cursor,
            viewport,
        );

        let held = tree.state.downcast_ref::<State>().held();
        let places = TouchLayout::new(layout.bounds(), self.aspect);
        let mut brush = Brush {
            renderer,
            theme,
            clip: *viewport,
            scale: places.scale,
        };
        brush.pad(&places, held);
        brush.faces(&places, held);
        brush.pills(&places, held);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.picture.as_widget_mut().overlay(
            &mut tree.children[0],
            picture_layout(layout),
            renderer,
            viewport,
            translation,
        )
    }
}

/// The layout of the picture, the only child.
fn picture_layout(layout: Layout<'_>) -> Layout<'_> {
    layout
        .children()
        .next()
        .expect("the layout keeps the picture")
}

/// Has an iPhone vibrate under the buttons, which takes something of its own
/// over them (see `nubo_frontend::haptics`). The app takes it away once the
/// buttons press nothing (`App::let_go_of_hidden_buttons`).
fn cover_for_haptics(places: &TouchLayout) {
    let [pad, others @ ..] = places.buttons();
    let button = |bounds: Rectangle, round| haptics::Button {
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
        round,
    };
    let [a, b, start, select, faces, pills] = others.map(|bounds| button(bounds, true));
    haptics::cover(&[button(pad, false), a, b, start, select, faces, pills]);
}

/// Draws the buttons.
struct Brush<'a> {
    renderer: &'a mut Renderer,
    theme: &'a Theme,
    clip: Rectangle,
    /// The buttons' scale (`TouchLayout::scale`).
    scale: f32,
}

impl Brush<'_> {
    /// The D-pad: a cross with an arrow on each end, lit while pressed.
    fn pad(&mut self, places: &TouchLayout, held: HeldKeys) {
        let idle = theme::touch_button(self.theme, false);
        for bar in places.pad_bars() {
            self.fill(bar, 10.0 * self.scale, &idle);
        }
        for (key, direction, icon) in ARMS {
            let arm = places.pad_arm(direction);
            let style = theme::touch_button(self.theme, held.contains(key));
            if held.contains(key) {
                self.fill(arm, 10.0 * self.scale, &style);
            }
            self.label(
                char::from(icon).to_string(),
                icons::FONT,
                arm.center(),
                26.0,
                &style,
            );
        }
    }

    /// A and B, and between them the button that presses both.
    fn faces(&mut self, places: &TouchLayout, held: HeldKeys) {
        let (a, b) = (held.contains(Key::A), held.contains(Key::B));
        self.round(places.b(), FACE_RADIUS, "B", 26.0, b);
        self.round(places.a(), FACE_RADIUS, "A", 26.0, a);
        self.round(places.faces, BOTH_FACES_RADIUS, "A+B", 14.0, a && b);
    }

    /// Select and Start, and between them the button that presses both.
    fn pills(&mut self, places: &TouchLayout, held: HeldKeys) {
        let (start, select) = (held.contains(Key::Start), held.contains(Key::Select));
        self.button(places.select(), PILL, "Select", 14.0, select);
        self.button(places.start(), PILL, "Start", 14.0, start);
        self.round(places.pills, BOTH_PILLS_RADIUS, "+", 20.0, start && select);
    }

    /// A round button with a label.
    fn round(&mut self, center: Point, radius: f32, label: &str, size: f32, held: bool) {
        let across = Size::new(2.0 * radius, 2.0 * radius);
        self.button(center, across, label, size, held);
    }

    /// A button of `size` with round ends and a label.
    fn button(&mut self, center: Point, size: Size, label: &str, text_size: f32, held: bool) {
        let style = theme::touch_button(self.theme, held);
        let bounds = centered(center, size * self.scale);
        self.fill(bounds, bounds.height / 2.0, &style);
        self.label(
            label.to_owned(),
            theme::BODY_FONT,
            center,
            text_size,
            &style,
        );
    }

    /// Fills `bounds`, with corners of `radius`, in the button's color.
    fn fill(&mut self, bounds: Rectangle, radius: f32, style: &theme::TouchButton) {
        self.renderer.fill_quad(
            Quad {
                bounds,
                border: iced::Border::default().rounded(radius),
                ..Quad::default()
            },
            style.background,
        );
    }

    /// Writes `content` around `center` in the button's text color.
    fn label(
        &mut self,
        content: String,
        font: Font,
        center: Point,
        size: f32,
        style: &theme::TouchButton,
    ) {
        self.renderer.fill_text(
            text::Text {
                content,
                bounds: LABEL_ROOM,
                size: Pixels(size * self.scale),
                line_height: text::LineHeight::Relative(1.0),
                font,
                align_x: text::Alignment::Center,
                align_y: alignment::Vertical::Center,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            },
            center,
            style.text,
            self.clip,
        );
    }
}

impl<'a, Message: Clone + 'a> From<TouchPad<'a, Message>> for Element<'a, Message> {
    fn from(pad: TouchPad<'a, Message>) -> Self {
        Element::new(pad)
    }
}
