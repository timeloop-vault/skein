//! The deep link the tray opens to raise the app.

/// `<scheme>://open`: the app's "raise the window" link (no path = focus).
#[must_use]
pub fn open_url(scheme: &str) -> String {
    format!("{scheme}://open")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_is_the_scheme_plus_open() {
        assert_eq!(open_url("skein"), "skein://open");
        assert_eq!(open_url("skein-local"), "skein-local://open");
        assert_eq!(open_url("skein-dev"), "skein-dev://open");
    }
}
