//! The on-screen buttons for playing on a phone or tablet: where they are
//! and which Game Boy buttons a finger presses. The widget that draws them
//! and follows the fingers is `ui/touch_pad.rs`.
//!
//! The buttons come in three groups: the D-pad, A and B, and Start and
//! Select. A finger belongs to the group it came down on until it lifts, so
//! a thumb can slide from one button to the next, or past the edge, without
//! letting go. Between A and B, and between Select and Start, is a button
//! that presses both.

use iced::{Point, Rectangle, Size, Vector};
use nubo_core::Key;

/// The width of the D-pad's square, before scaling like every size here.
const PAD_SIZE: f32 = 156.0;
/// How far from the D-pad's center a finger presses no direction.
const PAD_DEAD_ZONE: f32 = 12.0;
/// A finger on the D-pad presses two directions when the smaller of its
/// distances across and down is more than this share of the larger one. That
/// leaves each straight direction a wider slice than the diagonals.
const DIAGONAL_SHARE: f32 = 0.5;
/// The radius of A and B.
pub const FACE_RADIUS: f32 = 38.0;
/// The radius of the button that presses A and B together.
pub const BOTH_FACES_RADIUS: f32 = 23.0;
/// From the middle between B and A to A: A sits higher, as on a Game Boy.
const TO_A: Vector = Vector::new(57.0, -27.0);
/// The size of Start and Select.
pub const PILL: Size = Size::new(66.0, 38.0);
/// The radius of the button that presses Start and Select together.
pub const BOTH_PILLS_RADIUS: f32 = 19.0;
/// From the middle between Select and Start to the middle of Start.
const TO_START: f32 = 61.0;
/// How far outside its group a finger still counts as on it.
const REACH: f32 = 22.0;
/// The space between the buttons and the edges, and between the groups.
const MARGIN: f32 = 16.0;
/// The least and most the buttons shrink and grow to suit the screen.
const SCALES: (f32, f32) = (0.75, 1.25);
/// On a wide screen at least this high, a tablet's, the buttons keep at
/// least their full size.
const ROOMY_HEIGHT: f32 = 400.0;

/// The Game Boy buttons, in the order [`HeldKeys`] keeps them.
const KEYS: [Key; 8] = [
    Key::Up,
    Key::Down,
    Key::Left,
    Key::Right,
    Key::A,
    Key::B,
    Key::Start,
    Key::Select,
];

/// Which Game Boy buttons are held on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeldKeys([bool; KEYS.len()]);

impl HeldKeys {
    /// Just these buttons.
    pub fn of(keys: &[Key]) -> HeldKeys {
        HeldKeys(KEYS.map(|key| keys.contains(&key)))
    }

    pub fn contains(self, key: Key) -> bool {
        KEYS.iter()
            .zip(self.0)
            .any(|(&known, held)| known == key && held)
    }

    /// The buttons held here or in `other`.
    #[must_use]
    pub fn and(self, other: HeldKeys) -> HeldKeys {
        HeldKeys(std::array::from_fn(|index| self.0[index] || other.0[index]))
    }

    /// The buttons held in only one of this and `now`, with whether `now`
    /// holds them.
    pub fn changes_to(self, now: HeldKeys) -> impl Iterator<Item = (Key, bool)> {
        KEYS.into_iter()
            .zip(self.0.into_iter().zip(now.0))
            .filter(|(_, (before, after))| before != after)
            .map(|(key, (_, after))| (key, after))
    }
}

/// A group of on-screen buttons, which a finger stays with until it lifts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// The D-pad.
    Directions,
    /// A and B.
    Faces,
    /// Start and Select.
    Pills,
}

/// Where everything is on the game screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchLayout {
    /// Where the game's picture goes.
    pub picture: Rectangle,
    /// How much bigger the buttons are than the sizes in this file.
    pub scale: f32,
    /// The center of the D-pad.
    pub pad: Point,
    /// The middle between A and B.
    pub faces: Point,
    /// The middle between Select and Start.
    pub pills: Point,
}

impl TouchLayout {
    /// Lays out the picture and the buttons in `area`, for a picture `aspect`
    /// times as wide as it is high: the buttons go below the picture on an
    /// upright screen, and on both sides of it on a wide one.
    pub fn new(area: Rectangle, aspect: f32) -> TouchLayout {
        if area.height > area.width {
            Self::upright(area)
        } else {
            Self::wide(area, aspect)
        }
    }

    /// The buttons below the picture: the D-pad on the left, A and B on the
    /// right, and Select and Start under them in the middle.
    fn upright(area: Rectangle) -> TouchLayout {
        let faces = group_size(Group::Faces);
        let width = PAD_SIZE + faces.width + 3.0 * MARGIN;
        let height = PAD_SIZE + PILL.height + 3.0 * MARGIN;
        let scale = (area.width / width)
            .min(area.height * 0.5 / height)
            .clamp(SCALES.0, SCALES.1);

        let top = area.y + area.height - height * scale;
        let row = top + (MARGIN + PAD_SIZE / 2.0) * scale;
        TouchLayout {
            picture: Rectangle {
                height: (top - area.y).max(0.0),
                ..area
            },
            scale,
            pad: Point::new(area.x + (MARGIN + PAD_SIZE / 2.0) * scale, row),
            faces: Point::new(
                area.x + area.width - (MARGIN + faces.width / 2.0) * scale,
                row,
            ),
            pills: Point::new(
                area.center_x(),
                area.y + area.height - (MARGIN + PILL.height / 2.0) * scale,
            ),
        }
    }

    /// The buttons beside the picture: the D-pad on the left, and on the
    /// right A and B with Select and Start under them. The buttons are as big
    /// as the space beside a picture of the full height lets them be, but on
    /// a tablet, which has room for a big picture anyway, never small.
    fn wide(area: Rectangle, aspect: f32) -> TouchLayout {
        let faces = group_size(Group::Faces);
        let width = faces.width + 2.0 * MARGIN;
        let height = faces.height + PILL.height + 3.0 * MARGIN;
        let beside = (area.width - area.height * aspect) / 2.0;
        let smallest = (area.height / ROOMY_HEIGHT).clamp(SCALES.0, 1.0);
        let scale = (beside / width)
            .min(area.height / height)
            .clamp(smallest, SCALES.1);

        let side = width * scale;
        let top = area.center_y() - height * scale / 2.0;
        let right = area.x + area.width - side / 2.0;
        TouchLayout {
            picture: Rectangle {
                x: area.x + side,
                width: (area.width - 2.0 * side).max(0.0),
                ..area
            },
            scale,
            pad: Point::new(area.x + side / 2.0, area.center_y()),
            faces: Point::new(right, top + (MARGIN + faces.height / 2.0) * scale),
            pills: Point::new(
                right,
                top + (2.0 * MARGIN + faces.height + PILL.height / 2.0) * scale,
            ),
        }
    }

    /// The middle of a group of buttons.
    fn center(&self, group: Group) -> Point {
        match group {
            Group::Directions => self.pad,
            Group::Faces => self.faces,
            Group::Pills => self.pills,
        }
    }

    /// The center of A.
    pub fn a(&self) -> Point {
        self.faces + TO_A * self.scale
    }

    /// The center of B.
    pub fn b(&self) -> Point {
        self.faces - TO_A * self.scale
    }

    /// The center of Start.
    pub fn start(&self) -> Point {
        self.pills + Vector::new(TO_START * self.scale, 0.0)
    }

    /// The center of Select.
    pub fn select(&self) -> Point {
        self.pills - Vector::new(TO_START * self.scale, 0.0)
    }

    /// The two bars the D-pad's cross is made of: the one across and the
    /// upright one.
    pub fn pad_bars(&self) -> [Rectangle; 2] {
        let (long, short) = (PAD_SIZE * self.scale, PAD_SIZE * self.scale / 3.0);
        [
            centered(self.pad, Size::new(long, short)),
            centered(self.pad, Size::new(short, long)),
        ]
    }

    /// The end of the D-pad's cross that points `(across, down)`, each -1, 0
    /// or 1.
    pub fn pad_arm(&self, (across, down): (f32, f32)) -> Rectangle {
        let side = PAD_SIZE * self.scale / 3.0;
        centered(
            self.pad + Vector::new(across, down) * side,
            Size::new(side, side),
        )
    }

    /// Every button, those that press two at once last, since they lie
    /// between the others. The D-pad counts as one.
    pub fn buttons(&self) -> [Rectangle; 7] {
        let round = |center, radius: f32| {
            centered(center, Size::new(2.0 * radius, 2.0 * radius) * self.scale)
        };
        [
            centered(self.pad, group_size(Group::Directions) * self.scale),
            round(self.a(), FACE_RADIUS),
            round(self.b(), FACE_RADIUS),
            centered(self.start(), PILL * self.scale),
            centered(self.select(), PILL * self.scale),
            round(self.faces, BOTH_FACES_RADIUS),
            round(self.pills, BOTH_PILLS_RADIUS),
        ]
    }

    /// The group of buttons a finger coming down at `position` is on: the
    /// nearest, if one is within [`REACH`].
    pub fn group_at(&self, position: Point) -> Option<Group> {
        [Group::Directions, Group::Faces, Group::Pills]
            .into_iter()
            .map(|group| {
                let size = group_size(group) * self.scale;
                let bounds = centered(self.center(group), size);
                (group, bounds.distance(position))
            })
            .filter(|&(_, distance)| distance <= REACH * self.scale)
            .min_by(|(_, one), (_, other)| one.total_cmp(other))
            .map(|(group, _)| group)
    }

    /// The Game Boy buttons a finger of `group` presses at `position`,
    /// however far outside the group it has slid.
    pub fn keys_at(&self, group: Group, position: Point) -> HeldKeys {
        let from_center = (position - self.center(group)) * (1.0 / self.scale);
        match group {
            Group::Directions => directions(from_center),
            Group::Faces => {
                // How far along the line from B to A the finger is.
                let length = TO_A.x.hypot(TO_A.y);
                let along = (from_center.x * TO_A.x + from_center.y * TO_A.y) / length;
                one_or_both(along, BOTH_FACES_RADIUS, Key::B, Key::A)
            }
            Group::Pills => one_or_both(
                from_center.x,
                BOTH_PILLS_RADIUS + 4.0,
                Key::Select,
                Key::Start,
            ),
        }
    }
}

/// The directions a finger this far from the D-pad's center presses: none
/// close to it, else one, or two on a diagonal.
fn directions(from_center: Vector) -> HeldKeys {
    let (across, down) = (from_center.x.abs(), from_center.y.abs());
    if across.hypot(down) < PAD_DEAD_ZONE {
        return HeldKeys::default();
    }

    let mut keys = Vec::with_capacity(2);
    if across > down * DIAGONAL_SHARE {
        keys.push(if from_center.x < 0.0 {
            Key::Left
        } else {
            Key::Right
        });
    }
    if down > across * DIAGONAL_SHARE {
        keys.push(if from_center.y < 0.0 {
            Key::Up
        } else {
            Key::Down
        });
    }
    HeldKeys::of(&keys)
}

/// Both buttons within `middle` of the point halfway between them, else the
/// one on the side `along` is on.
fn one_or_both(along: f32, middle: f32, before: Key, after: Key) -> HeldKeys {
    if along.abs() <= middle {
        HeldKeys::of(&[before, after])
    } else if along < 0.0 {
        HeldKeys::of(&[before])
    } else {
        HeldKeys::of(&[after])
    }
}

/// The size of the rectangle around a group of buttons, before scaling.
fn group_size(group: Group) -> Size {
    match group {
        Group::Directions => Size::new(PAD_SIZE, PAD_SIZE),
        Group::Faces => Size::new(
            2.0 * (TO_A.x.abs() + FACE_RADIUS),
            2.0 * (TO_A.y.abs() + FACE_RADIUS),
        ),
        Group::Pills => Size::new(2.0 * TO_START + PILL.width, PILL.height),
    }
}

/// The rectangle of `size` around `center`.
pub fn centered(center: Point, size: Size) -> Rectangle {
    Rectangle::new(
        Point::new(center.x - size.width / 2.0, center.y - size.height / 2.0),
        size,
    )
}

#[cfg(test)]
mod tests;
