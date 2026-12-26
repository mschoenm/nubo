//! Tests for where the on-screen buttons go and what a finger on them
//! presses.

use super::{Group, HeldKeys, PILL, TouchLayout, centered, group_size};
use iced::{Point, Rectangle, Size, Vector};
use nubo_core::Key;

const GAME_BOY: f32 = 160.0 / 144.0;
const SUPER_GAME_BOY: f32 = 256.0 / 224.0;

/// The game screen's area, below the bar, on phones and tablets held both
/// ways: from a small iPhone to a large iPad.
const AREAS: [(f32, f32); 9] = [
    (320.0, 460.0),
    (360.0, 560.0),
    (390.0, 618.0),
    (430.0, 720.0),
    (568.0, 240.0),
    (667.0, 285.0),
    (844.0, 295.0),
    (820.0, 1060.0),
    (1180.0, 700.0),
];

fn layout(width: f32, height: f32) -> TouchLayout {
    TouchLayout::new(area(width, height), GAME_BOY)
}

/// The area below a bar 46 pixels high.
fn area(width: f32, height: f32) -> Rectangle {
    Rectangle::new(Point::new(0.0, 46.0), Size::new(width, height))
}

/// What a finger coming down at `position` presses.
fn pressed(layout: &TouchLayout, position: Point) -> HeldKeys {
    layout
        .group_at(position)
        .map_or_else(HeldKeys::default, |group| layout.keys_at(group, position))
}

#[test]
fn everything_fits_without_overlapping_on_every_screen() {
    for (width, height) in AREAS {
        for aspect in [GAME_BOY, SUPER_GAME_BOY] {
            let area = area(width, height);
            let layout = TouchLayout::new(area, aspect);
            let parts = [
                layout.picture,
                centered(layout.pad, group_size(Group::Directions) * layout.scale),
                centered(layout.faces, group_size(Group::Faces) * layout.scale),
                centered(layout.pills, group_size(Group::Pills) * layout.scale),
            ];

            for (index, part) in parts.iter().enumerate() {
                assert!(
                    part.x >= area.x - 0.01
                        && part.y >= area.y - 0.01
                        && part.x + part.width <= area.x + area.width + 0.01
                        && part.y + part.height <= area.y + area.height + 0.01,
                    "part {index} leaves a {width}×{height} screen"
                );
                for other in &parts[index + 1..] {
                    assert!(
                        part.intersection(other).is_none(),
                        "part {index} overlaps on a {width}×{height} screen"
                    );
                }
            }
            assert!(
                layout.picture.width >= 160.0 && layout.picture.height >= 144.0,
                "the picture is too small on a {width}×{height} screen"
            );
        }
    }
}

#[test]
fn each_button_presses_its_own_key() {
    for (width, height) in AREAS {
        let layout = layout(width, height);
        for (position, key) in [
            (layout.a(), Key::A),
            (layout.b(), Key::B),
            (layout.start(), Key::Start),
            (layout.select(), Key::Select),
            (layout.pad_arm((0.0, -1.0)).center(), Key::Up),
            (layout.pad_arm((0.0, 1.0)).center(), Key::Down),
            (layout.pad_arm((-1.0, 0.0)).center(), Key::Left),
            (layout.pad_arm((1.0, 0.0)).center(), Key::Right),
        ] {
            assert_eq!(pressed(&layout, position), HeldKeys::of(&[key]));
        }
    }
}

#[test]
fn one_finger_between_two_buttons_presses_both() {
    for (width, height) in AREAS {
        let layout = layout(width, height);
        assert_eq!(
            pressed(&layout, layout.faces),
            HeldKeys::of(&[Key::A, Key::B])
        );
        assert_eq!(
            pressed(&layout, layout.pills),
            HeldKeys::of(&[Key::Start, Key::Select])
        );
    }
}

#[test]
fn the_corners_of_the_d_pad_press_two_directions_and_its_center_none() {
    let layout = layout(390.0, 618.0);
    assert_eq!(
        pressed(&layout, layout.pad + Vector::new(40.0, -40.0)),
        HeldKeys::of(&[Key::Up, Key::Right])
    );
    // A thumb a little off a straight line still goes straight.
    assert_eq!(
        pressed(&layout, layout.pad + Vector::new(-50.0, 20.0)),
        HeldKeys::of(&[Key::Left])
    );
    assert_eq!(pressed(&layout, layout.pad), HeldKeys::default());
}

#[test]
fn a_finger_keeps_its_group_when_it_slides_away() {
    let layout = layout(390.0, 618.0);
    assert_eq!(
        layout.keys_at(Group::Directions, layout.pad + Vector::new(300.0, 0.0)),
        HeldKeys::of(&[Key::Right])
    );
    assert_eq!(
        layout.keys_at(Group::Faces, layout.pad),
        HeldKeys::of(&[Key::B])
    );
}

#[test]
fn a_finger_on_the_picture_presses_nothing() {
    for (width, height) in AREAS {
        let layout = layout(width, height);
        assert_eq!(layout.group_at(layout.picture.center()), None);
    }
}

#[test]
fn a_finger_just_beside_a_button_still_presses_it() {
    let layout = layout(390.0, 618.0);
    let below = layout.start() + Vector::new(0.0, PILL.height / 2.0 * layout.scale + 8.0);
    assert_eq!(pressed(&layout, below), HeldKeys::of(&[Key::Start]));
}

#[test]
fn only_the_keys_that_changed_are_reported() {
    let before = HeldKeys::of(&[Key::Left, Key::B]);
    let after = HeldKeys::of(&[Key::Left, Key::A]);
    let changes: Vec<_> = before.changes_to(after).collect();
    assert_eq!(changes, [(Key::A, true), (Key::B, false)]);
}

#[test]
fn every_button_is_listed_where_a_finger_presses_it() {
    for (width, height) in AREAS {
        let layout = layout(width, height);
        let [_, buttons @ ..] = layout.buttons();
        let keys: [&[Key]; 6] = [
            &[Key::A],
            &[Key::B],
            &[Key::Start],
            &[Key::Select],
            &[Key::A, Key::B],
            &[Key::Start, Key::Select],
        ];
        for (button, keys) in buttons.iter().zip(keys) {
            assert_eq!(pressed(&layout, button.center()), HeldKeys::of(keys));
        }
        assert_eq!(layout.buttons()[0].center(), layout.pad);
    }
}
