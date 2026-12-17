//! Which network icon the bar shows: the connection in use, not just any adapter that happens to be connected.
//! Pure, so the rule can be tested on the host (see the tests at the bottom).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Link {
    Wifi(i32),       // on wifi with internet, signal 0..100
    NoInternet(i32), // on wifi, but no way out
    Cable,           // internet over a wired (non-Wi-Fi) connection
    Offline,         // no connection at all
}

/// The icon state for the current connection.
/// `wifi`: Wi-Fi signal 0..100, -1 when no Wi-Fi interface is connected.
/// `online`: Windows sees a way to the internet.
/// `wired`: the interface that carries the default route is not Wi-Fi.
pub(crate) fn link(wifi: i32, online: bool, wired: bool) -> Link {
    if wired {
        // A cable in use outranks a Wi-Fi adapter that is still connected: Windows' own tray icon shows
        // the connection it actually routes over (#555).
        return if online { Link::Cable } else { Link::Offline };
    }
    match (wifi, online) {
        (q, true) if q >= 0 => Link::Wifi(q),
        (q, false) if q >= 0 => Link::NoInternet(q),
        (_, true) => Link::Cable,
        _ => Link::Offline,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_states_are_kept() {
        assert_eq!(link(80, true, false), Link::Wifi(80));
        assert_eq!(link(80, false, false), Link::NoInternet(80)); // wifi without a way out: the warning icon
        assert_eq!(link(-1, true, false), Link::Cable);
        assert_eq!(link(-1, false, false), Link::Offline); // nothing at all: the crossed-out wifi icon
    }

    #[test]
    fn a_cable_in_use_outranks_connected_wifi() {
        assert_eq!(link(80, true, true), Link::Cable);
        assert_eq!(link(80, false, true), Link::Offline);
    }
}
