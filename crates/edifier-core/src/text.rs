//! Labels shown to the user, shared by the CLI, the tray and the window.

use edifier_proto::model::{Input, PairedStatus, SubOut};

use crate::i18n::tr;
use crate::state::Link;
use crate::trf;

pub fn input(input: Input) -> &'static str {
    match input {
        Input::Bluetooth => "Bluetooth",
        Input::Usb => "USB",
        Input::Hdmi => "HDMI",
        Input::Optical => tr("Optique", "Optical"),
        Input::Aux => "AUX",
    }
}

pub fn sub_out(level: SubOut) -> &'static str {
    match level {
        SubOut::Low => tr("Faible", "Low"),
        SubOut::Medium => tr("Moyen", "Medium"),
        SubOut::High => tr("Fort", "High"),
    }
}

/// One line describing the link, for status displays.
pub fn link(link: Link) -> &'static str {
    match link {
        Link::NoAdapter => tr("Aucun adaptateur Bluetooth", "No Bluetooth adapter"),
        Link::AdapterOff => tr("Bluetooth du PC désactivé", "Bluetooth is off on this PC"),
        Link::Searching => tr("Enceinte introuvable (en veille ?)", "Speaker not found (in standby?)"),
        Link::Connecting => tr("Connexion…", "Connecting…"),
        Link::Connected => tr("Connectée", "Connected"),
    }
}

/// Why a connect or disconnect request failed, `None` when it succeeded.
pub fn paired_failure(status: PairedStatus) -> Option<String> {
    let text = match status {
        PairedStatus::Done => return None,
        PairedStatus::Pending => tr("l'enceinte n'a pas donné de résultat", "the speaker gave no result"),
        PairedStatus::Failed => tr(
            "l'appareil n'a pas pu être joint (Bluetooth activé, à portée ?)",
            "the device could not be reached (Bluetooth on, in range?)",
        ),
        PairedStatus::HdCodecActive => {
            tr("désactivez d'abord le codec haute définition", "turn off the HD audio codec first")
        }
        PairedStatus::MultipointOff => tr(
            "un autre appareil est déjà connecté : activez le multipoint ou déconnectez-le",
            "another device is already connected: turn on multipoint or disconnect it",
        ),
        PairedStatus::Other(code) => {
            return Some(trf!("l'enceinte a répondu par le code {code}", "the speaker answered with code {code}"));
        }
    };
    Some(text.to_owned())
}
