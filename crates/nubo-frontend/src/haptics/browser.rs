//! Vibrating in the browser (see the module above).

use super::Button;
use std::cell::RefCell;
use std::sync::LazyLock;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Element, Event, HtmlElement, PointerEvent, PointerEventInit};

/// How long a press vibrates, in milliseconds. Some phones leave out
/// anything much shorter.
const PRESS_MILLISECONDS: u32 = 12;

/// The touches a switch hands on to the canvas.
const POINTER_EVENTS: [&str; 4] = ["pointerdown", "pointermove", "pointerup", "pointercancel"];

/// Whether the page can vibrate the phone.
static VIBRATES: LazyLock<bool> =
    LazyLock::new(|| web_sys::window().is_some_and(|window| has(&window.navigator(), "vibrate")));

/// Whether the browser has the switch control, as Safari does.
static HAS_SWITCHES: LazyLock<bool> = LazyLock::new(|| {
    document()
        .and_then(|document| document.create_element("input").ok())
        .is_some_and(|input| has(&input, "switch"))
});

thread_local! {
    /// The switches on the page and the buttons they lie over.
    static SWITCHES: RefCell<(Vec<Button>, Vec<HtmlElement>)> = RefCell::default();
}

/// Vibrates the phone for a moment, if the page can.
pub fn vibrate() {
    if *VIBRATES && let Some(window) = web_sys::window() {
        let _ = window.navigator().vibrate_with_duration(PRESS_MILLISECONDS);
    }
}

/// Puts a switch over each of `buttons` and takes away any others. Switches
/// already there are moved rather than made again, so a finger on one keeps
/// its touch.
pub fn cover(buttons: &[Button]) {
    if *VIBRATES || !*HAS_SWITCHES {
        return;
    }
    SWITCHES.with_borrow_mut(|(covered, switches)| {
        if covered == buttons {
            return;
        }
        for switch in switches.drain(buttons.len().min(switches.len())..) {
            switch.remove();
        }
        while switches.len() < buttons.len() {
            let Some(switch) = new_switch() else {
                break;
            };
            switches.push(switch);
        }
        for (switch, button) in switches.iter().zip(buttons) {
            let _ = switch.set_attribute("style", &style(button));
        }
        buttons.clone_into(covered);
    });
}

/// The style that puts an invisible switch over `button`. It keeps the
/// browser's own look, without which Safari doesn't vibrate, and
/// `clip-path` keeps the corners outside a round button from taking touches.
fn style(button: &Button) -> String {
    let Button {
        x,
        y,
        width,
        height,
        round,
    } = button;
    let radius = if *round { height / 2.0 } else { 0.0 };
    format!(
        "position: fixed; left: {x}px; top: {y}px; width: {width}px; height: {height}px; \
         margin: 0; opacity: 0; touch-action: none; clip-path: inset(0 round {radius}px);"
    )
}

/// Adds a switch to the page that hands its touches on to the canvas, and
/// leaves the keyboard's focus there too.
fn new_switch() -> Option<HtmlElement> {
    let document = document()?;
    let switch: HtmlElement = document.create_element("input").ok()?.dyn_into().ok()?;
    for (name, value) in [
        ("type", "checkbox"),
        ("switch", ""),
        ("tabindex", "-1"),
        ("aria-hidden", "true"),
    ] {
        switch.set_attribute(name, value).ok()?;
    }

    let hand_on = Closure::<dyn Fn(PointerEvent)>::new(|event: PointerEvent| {
        event.stop_propagation();
        if let Some(copy) = copy(&event)
            && let Some(canvas) = canvas()
        {
            let _ = canvas.dispatch_event(&copy);
        }
    })
    .into_js_value();
    for name in POINTER_EVENTS {
        switch
            .add_event_listener_with_callback(name, hand_on.unchecked_ref())
            .ok()?;
    }
    // Focus moves as the mouse button goes down, which a tap imitates. A
    // canvas without focus would pause the game.
    let keep_focus =
        Closure::<dyn Fn(Event)>::new(|event: Event| event.prevent_default()).into_js_value();
    switch
        .add_event_listener_with_callback("mousedown", keep_focus.unchecked_ref())
        .ok()?;

    document.body()?.append_child(&switch).ok()?;
    Some(switch)
}

/// A copy of a touch to send to the canvas. Browsers that merge movements
/// list the ones in an event, which winit reads instead of the event itself,
/// so a copied movement lists one: itself.
fn copy(event: &PointerEvent) -> Option<PointerEvent> {
    let details = PointerEventInit::new();
    details.set_bubbles(true);
    details.set_cancelable(true);
    details.set_pointer_id(event.pointer_id());
    details.set_pointer_type(&event.pointer_type());
    details.set_is_primary(event.is_primary());
    details.set_client_x(event.client_x());
    details.set_client_y(event.client_y());
    details.set_button(event.button());
    details.set_buttons(event.buttons());
    details.set_pressure(event.pressure());

    let new = || PointerEvent::new_with_event_init_dict(&event.type_(), &details).ok();
    if event.type_() == "pointermove" {
        details.set_coalesced_events(&js_sys::Array::of1(&new()?.into()));
    }
    new()
}

/// The canvas the app draws on.
fn canvas() -> Option<Element> {
    document()?.query_selector("canvas").ok()?
}

fn document() -> Option<Document> {
    web_sys::window()?.document()
}

/// Whether `object` has something called `name`.
fn has(object: &JsValue, name: &str) -> bool {
    js_sys::Reflect::has(object, &name.into()).unwrap_or(false)
}
