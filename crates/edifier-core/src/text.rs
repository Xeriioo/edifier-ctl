//! French labels shown to the user, shared by the CLI, the tray and the window.

use edifier_proto::model::{Input, SubOut};

use crate::state::Link;

pub const fn input(input: Input) -> &'static str {
    match input {
        Input::Bluetooth => "Bluetooth",
        Input::Usb => "USB",
        Input::Hdmi => "HDMI",
        Input::Optical => "Optique",
        Input::Aux => "AUX",
    }
}

pub const fn sub_out(level: SubOut) -> &'static str {
    match level {
        SubOut::Low => "Faible",
        SubOut::Medium => "Moyen",
        SubOut::High => "Fort",
    }
}

/// One line describing the link, for status displays.
pub const fn link(link: Link) -> &'static str {
    match link {
        Link::NoAdapter => "Aucun adaptateur Bluetooth",
        Link::AdapterOff => "Bluetooth du PC désactivé",
        Link::Searching => "Enceinte introuvable (en veille ?)",
        Link::Connecting => "Connexion…",
        Link::Connected => "Connectée",
    }
}
