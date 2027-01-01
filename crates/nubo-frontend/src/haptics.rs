//! A short vibration under the finger for on-screen buttons, in the browser.
//!
//! Android's browsers let a page vibrate the phone ([`press`]), so a button
//! is felt as it goes down. Safari has nothing like it. The one thing on a
//! page an iPhone vibrates for is its own switch control, when a finger flips
//! it, and since iOS 26.5 a script can't flip it instead. So on an iPhone
//! invisible switches lie over the buttons ([`cover`]) and hand every touch
//! on to the page's canvas, where the app hears it. Safari flips a switch as
//! the finger lifts, so that is when a button is felt there.
//!
//! The desktop build does nothing here.

/// A button's place in the window, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Button {
    /// Its left edge.
    pub x: f32,
    /// Its top edge.
    pub y: f32,
    /// How wide it is.
    pub width: f32,
    /// How high it is.
    pub height: f32,
    /// Whether its ends are round, rather than its corners square.
    pub round: bool,
}

/// Vibrates for a button that just went down, where a page can do that.
pub fn press() {
    #[cfg(all(feature = "web", not(feature = "desktop")))]
    browser::vibrate();
}

/// Lays switches over `buttons`, and takes away the ones that were there, on
/// an iPhone; does nothing elsewhere. Later buttons lie over earlier ones.
#[cfg_attr(
    not(all(feature = "web", not(feature = "desktop"))),
    expect(unused_variables, reason = "only the browser has switches")
)]
pub fn cover(buttons: &[Button]) {
    #[cfg(all(feature = "web", not(feature = "desktop")))]
    browser::cover(buttons);
}

#[cfg(all(feature = "web", not(feature = "desktop")))]
mod browser;
