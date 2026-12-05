//! `edifctl`: command-line control of the speaker through `edifierd`.
//!
//! Meant for scripts and key bindings, e.g. in Hyprland:
//! `bind = , XF86AudioRaiseVolume, exec, edifctl up`.

use std::process::ExitCode;

use anyhow::{Context as _, Result, bail};
use clap::{CommandFactory as _, FromArgMatches as _, Parser, Subcommand, ValueEnum};
use edifier_core::i18n::{Lang, lang, tr};
use edifier_core::ipc::{Client, Message, Request};
use edifier_core::proto::model::{
    EQ_BANDS_HZ, EqGain, Input, Mac, MasterSide, Playback, PowerOnVolume, Preset, SubOut, Volume,
};
use edifier_core::{AutoOff, Change, Snapshot, Speaker, text, trf};

#[derive(Debug, Parser)]
#[command(version, about = "Control the Edifier speaker through edifierd")]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Full status (default command)
    Status {
        /// JSON output, for scripts
        #[arg(long)]
        json: bool,
    },
    /// Show or set the volume (0–50): `vol 20`, `vol +3`, `vol -3`
    #[command(alias = "volume")]
    Vol {
        #[arg(allow_hyphen_values = true)]
        level: Option<String>,
    },
    /// Volume up
    Up {
        #[arg(default_value_t = 1)]
        step: u8,
    },
    /// Volume down
    Down {
        #[arg(default_value_t = 1)]
        step: u8,
    },
    /// Switch input
    Input { source: InputArg },
    /// Switch sound preset
    Preset { preset: PresetArg },
    /// Custom EQ: no argument shows the bands, `eq 2 +1.5` sets one band, `eq flat` resets
    /// them all to 0
    Eq {
        #[arg(allow_hyphen_values = true, num_args = 0..=2)]
        args: Vec<String>,
    },
    /// Subwoofer output level
    Sub { level: SubArg },
    /// Two Bluetooth sources connected at once
    Multipoint { state: OnOff },
    /// Power saving mode
    PowerSave { state: OnOff },
    /// Speaker prompt tones
    Tone { state: OnOff },
    /// Power-on volume: `restore` keeps the last volume, `range` caps it
    PowerOnVolume { mode: PowerOnArg },
    /// Timed power-off in minutes, or `off`
    AutoOff { minutes: String },
    /// Rename the speaker (35 bytes max)
    Name { name: String },
    /// Which side the active speaker (the one with the inputs) stands on
    Channel {
        side: SideArg,
        #[arg(long)]
        yes: bool,
    },
    /// Paired Bluetooth devices
    Devices,
    /// Connect a paired device
    Connect { mac: String },
    /// Disconnect a paired device
    Disconnect { mac: String },
    /// Forget a paired device
    Forget {
        mac: String,
        #[arg(long)]
        yes: bool,
    },
    /// Resume playback
    Play,
    /// Pause playback
    Pause,
    /// Next track
    Next,
    /// Previous track
    Prev,
    /// Power the speaker off (it cannot be powered on again over BLE)
    PowerOff {
        #[arg(long)]
        yes: bool,
    },
    /// Re-read the whole state from the speaker
    Refresh,
    /// Print every state change
    Watch {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum InputArg {
    #[value(alias = "bluetooth")]
    Bt,
    Usb,
    Hdmi,
    #[value(alias = "opt", alias = "optique")]
    Optical,
    Aux,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum PresetArg {
    Classic,
    Monitor,
    Dynamic,
    Custom,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SubArg {
    Low,
    #[value(alias = "med")]
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OnOff {
    On,
    Off,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum PowerOnArg {
    Restore,
    Range,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SideArg {
    Left,
    Right,
}

impl From<InputArg> for Input {
    fn from(v: InputArg) -> Self {
        match v {
            InputArg::Bt => Self::Bluetooth,
            InputArg::Usb => Self::Usb,
            InputArg::Hdmi => Self::Hdmi,
            InputArg::Optical => Self::Optical,
            InputArg::Aux => Self::Aux,
        }
    }
}

impl From<PresetArg> for Preset {
    fn from(v: PresetArg) -> Self {
        match v {
            PresetArg::Classic => Self::Classic,
            PresetArg::Monitor => Self::Monitor,
            PresetArg::Dynamic => Self::Dynamic,
            PresetArg::Custom => Self::Custom,
        }
    }
}

impl From<SubArg> for SubOut {
    fn from(v: SubArg) -> Self {
        match v {
            SubArg::Low => Self::Low,
            SubArg::Medium => Self::Medium,
            SubArg::High => Self::High,
        }
    }
}

impl From<PowerOnArg> for PowerOnVolume {
    fn from(v: PowerOnArg) -> Self {
        match v {
            PowerOnArg::Restore => Self::Restore,
            PowerOnArg::Range => Self::Range,
        }
    }
}

impl From<OnOff> for bool {
    fn from(v: OnOff) -> Self {
        matches!(v, OnOff::On)
    }
}

/// French help, applied over the English doc comments when the system language is French.
const HELP_FR: &[(&str, &str)] = &[
    ("status", "État complet (commande par défaut)"),
    ("vol", "Affiche ou règle le volume (0–50) : `vol 20`, `vol +3`, `vol -3`"),
    ("up", "Monte le volume"),
    ("down", "Baisse le volume"),
    ("input", "Change l'entrée"),
    ("preset", "Change le préréglage sonore"),
    (
        "eq",
        "Égaliseur personnalisé : sans argument affiche les bandes, `eq 2 +1.5` règle une bande, `eq flat` remet tout à 0",
    ),
    ("sub", "Niveau de la sortie caisson de basses"),
    ("multipoint", "Connexion de deux sources Bluetooth à la fois"),
    ("power-save", "Mode économie d'énergie"),
    ("tone", "Bips de l'enceinte"),
    ("power-on-volume", "Volume à l'allumage : `restore` reprend le dernier volume, `range` le borne"),
    ("auto-off", "Arrêt programmé en minutes, ou `off`"),
    ("name", "Renomme l'enceinte (35 octets max)"),
    ("channel", "Côté où se trouve l'enceinte active (celle qui a les branchements)"),
    ("devices", "Appareils Bluetooth mémorisés"),
    ("connect", "Connecte un appareil mémorisé"),
    ("disconnect", "Déconnecte un appareil mémorisé"),
    ("forget", "Oublie un appareil mémorisé"),
    ("play", "Reprend la lecture"),
    ("pause", "Met en pause"),
    ("next", "Piste suivante"),
    ("prev", "Piste précédente"),
    ("power-off", "Éteint l'enceinte (elle ne pourra pas être rallumée en BLE)"),
    ("refresh", "Relit tout l'état depuis l'enceinte"),
    ("watch", "Affiche chaque changement d'état"),
];

fn command() -> clap::Command {
    let mut command = Cli::command();
    if lang() == Lang::French {
        command = command.about("Contrôle de l'enceinte Edifier via edifierd");
        for (name, about) in HELP_FR {
            command = command.mut_subcommand(*name, |c| c.about(*about));
        }
        command = command.mut_subcommand("status", |c| c.mut_arg("json", |a| a.help("Sortie JSON, pour les scripts")));
    }
    command
}

fn main() -> ExitCode {
    let cli = Cli::from_arg_matches(&command().get_matches()).unwrap_or_else(|e| e.exit());
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("edifctl: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let mut client = Client::connect()?;
    let change = match cli.command.unwrap_or(Cmd::Status { json: false }) {
        Cmd::Status { json } => {
            let snapshot = client.get()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&snapshot)?);
            } else {
                print_status(&snapshot);
            }
            return Ok(());
        }
        Cmd::Vol { level: None } => {
            let speaker = connected(&mut client)?;
            println!("{}", speaker.volume.map_or("?".into(), |v| v.get().to_string()));
            return Ok(());
        }
        Cmd::Vol { level: Some(level) } => parse_volume(&level)?,
        Cmd::Up { step } => Change::VolumeBy(i8::try_from(step).context(tr("pas trop grand", "step too large"))?),
        Cmd::Down { step } => Change::VolumeBy(-i8::try_from(step).context(tr("pas trop grand", "step too large"))?),
        Cmd::Input { source } => Change::Input(source.into()),
        Cmd::Preset { preset } => Change::Preset(preset.into()),
        Cmd::Eq { args } => match args.as_slice() {
            [] => {
                print_eq(&connected(&mut client)?);
                return Ok(());
            }
            [flat] if flat == "flat" => Change::EqBands([EqGain::FLAT; 9]),
            [band, db] => parse_band(band, db)?,
            _ => bail!(tr(
                "usage : `edifctl eq`, `edifctl eq <bande 1-9> <dB>` ou `edifctl eq flat`",
                "usage: `edifctl eq`, `edifctl eq <band 1-9> <dB>` or `edifctl eq flat`"
            )),
        },
        Cmd::Sub { level } => Change::SubOut(level.into()),
        Cmd::Multipoint { state } => Change::Multipoint(state.into()),
        Cmd::PowerSave { state } => Change::PowerSave(state.into()),
        Cmd::Tone { state } => Change::PromptTone(state.into()),
        Cmd::PowerOnVolume { mode } => Change::PowerOnVolume(mode.into()),
        Cmd::AutoOff { minutes } if minutes == "off" => Change::AutoOff(None),
        Cmd::AutoOff { minutes } => {
            Change::AutoOff(Some(minutes.parse().context("nombre de minutes ou `off` attendu")?))
        }
        Cmd::Name { name } => Change::Name(name),
        Cmd::Channel { side, yes } => {
            confirm(yes, tr("les canaux gauche et droit s'inversent", "the left and right channels swap"))?;
            Change::Channel(match side {
                SideArg::Left => MasterSide::Left,
                SideArg::Right => MasterSide::Right,
            })
        }
        Cmd::Devices => {
            print_devices(&connected(&mut client)?);
            return Ok(());
        }
        Cmd::Connect { mac } => Change::ConnectPaired(parse_mac(&mac)?),
        Cmd::Disconnect { mac } => Change::DisconnectPaired(parse_mac(&mac)?),
        Cmd::Forget { mac, yes } => {
            confirm(yes, tr("l'appareil devra être appairé à nouveau", "the device will have to be paired again"))?;
            Change::ForgetPaired(parse_mac(&mac)?)
        }
        Cmd::Play => Change::Playback(Playback::Play),
        Cmd::Pause => Change::Playback(Playback::Pause),
        Cmd::Next => Change::Playback(Playback::Next),
        Cmd::Prev => Change::Playback(Playback::Previous),
        Cmd::PowerOff { yes } => {
            confirm(
                yes,
                tr(
                    "l'enceinte ne pourra être rallumée qu'à la télécommande ou au bouton",
                    "the speaker can then only be powered on with the remote or its button",
                ),
            )?;
            Change::PowerOff
        }
        Cmd::Refresh => {
            client.refresh()?;
            return Ok(());
        }
        Cmd::Watch { json } => return watch(&mut client, json),
    };
    let outcome = outcome(&change);
    client.apply(change)?;
    if let Some(outcome) = outcome {
        println!("{outcome}");
    }
    Ok(())
}

/// What to print after a change that has no visible effect on the speaker.
fn outcome(change: &Change) -> Option<&'static str> {
    match change {
        Change::ConnectPaired(_) => Some(tr("Appareil connecté.", "Device connected.")),
        Change::DisconnectPaired(_) => Some(tr("Appareil déconnecté.", "Device disconnected.")),
        _ => None,
    }
}

fn connected(client: &mut Client) -> Result<Speaker> {
    let snapshot = client.get()?;
    if !snapshot.link.is_connected() {
        bail!(trf!(
            "enceinte non connectée : {}",
            "speaker not connected: {}",
            text::link(snapshot.link).to_lowercase()
        ));
    }
    Ok(snapshot.speaker)
}

fn confirm(yes: bool, consequence: &str) -> Result<()> {
    if !yes {
        bail!(trf!(
            "{consequence} ; relancez avec --yes pour confirmer",
            "{consequence}; run again with --yes to confirm"
        ));
    }
    Ok(())
}

fn parse_volume(level: &str) -> Result<Change> {
    let bad = || {
        trf!(
            "volume invalide « {level} » : attendu 0–50, +N ou -N",
            "invalid volume \"{level}\": expected 0–50, +N or -N"
        )
    };
    if level.starts_with(['+', '-']) {
        return Ok(Change::VolumeBy(level.parse().with_context(bad)?));
    }
    let n: u8 = level.parse().with_context(bad)?;
    Ok(Change::Volume(Volume::new(n).with_context(bad)?))
}

fn parse_band(band: &str, db: &str) -> Result<Change> {
    let band_range = || tr("bande attendue entre 1 et 9", "band expected between 1 and 9");
    let band: usize = band.parse().with_context(band_range)?;
    if !(1..=9).contains(&band) {
        bail!(band_range());
    }
    let db: f32 =
        db.replace(',', ".").parse().context(tr("gain en dB attendu, ex. -1.5", "gain in dB expected, e.g. -1.5"))?;
    let half = (db * 2.0).round();
    #[allow(clippy::cast_possible_truncation)] // range-checked just below
    let gain = ((half - db * 2.0).abs() < 1e-3).then(|| EqGain::from_half_db(half as i8)).flatten();
    let gain = gain.context(tr(
        "gain attendu entre -3 et +3 dB, par pas de 0,5",
        "gain expected between -3 and +3 dB, in 0.5 steps",
    ))?;
    Ok(Change::EqBand { band: band - 1, gain })
}

fn parse_mac(text: &str) -> Result<Mac> {
    let bytes: Vec<u8> = text.split(':').map(|b| u8::from_str_radix(b, 16)).collect::<Result<_, _>>()?;
    let bytes: [u8; 6] = bytes
        .try_into()
        .ok()
        .context(tr("adresse attendue au format AA:BB:CC:DD:EE:FF", "address expected as AA:BB:CC:DD:EE:FF"))?;
    Ok(Mac(bytes))
}

fn on_off(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => tr("activé", "on"),
        Some(false) => tr("désactivé", "off"),
        None => "?",
    }
}

fn print_status(snapshot: &Snapshot) {
    let s = &snapshot.speaker;
    let name = s.name.as_deref().unwrap_or(tr("Enceinte Edifier", "Edifier speaker"));
    println!("{name} — {}", text::link(snapshot.link).to_lowercase());
    let row = |fr: &str, en: &str, value: &str| println!("  {:<17}{value}", tr_dyn(fr, en));
    if let Some(address) = &snapshot.address {
        row("Adresse BLE", "BLE address", address);
    }
    if s == &Speaker::default() {
        return;
    }
    let opt = |v: Option<String>| v.unwrap_or_else(|| "?".into());
    row("Firmware", "Firmware", &opt(s.firmware.map(|f| f.to_string())));
    row("Volume", "Volume", &format!("{}/{}", opt(s.volume.map(|v| v.get().to_string())), Volume::MAX));
    row("Entrée", "Input", &opt(s.input.map(|i| text::input(i).to_owned())));
    row("Préréglage", "Preset", &opt(s.preset.map(|p| p.label().to_owned())));
    row("Sortie caisson", "Sub Out", &opt(s.sub_out.map(|l| text::sub_out(l).to_owned())));
    row("Multipoint", "Multipoint", on_off(s.multipoint));
    row("Économie énergie", "Power saving", on_off(s.power_save));
    row("Bips", "Prompt tones", on_off(s.prompt_tone));
    let pov = s.power_on_volume.map(|m| match m {
        PowerOnVolume::Restore => tr("dernier volume", "last volume").to_owned(),
        PowerOnVolume::Range => tr("borné", "capped").to_owned(),
    });
    row("Volume allumage", "Power-on volume", &opt(pov));
    let off = s.auto_off.map(|a| match a {
        AutoOff::Disabled => tr("désactivé", "off").to_owned(),
        AutoOff::In(m) => trf!("dans {m} min", "in {m} min"),
    });
    row("Arrêt programmé", "Timed power-off", &opt(off));
    let side = s.channel.map(|c| match c {
        MasterSide::Right => tr("droite", "right").to_owned(),
        MasterSide::Left => tr("gauche", "left").to_owned(),
    });
    row("Enceinte active", "Active speaker", &opt(side));
}

/// [`tr`] for borrowed text.
fn tr_dyn<'a>(french: &'a str, english: &'a str) -> &'a str {
    if lang() == Lang::French { french } else { english }
}

fn print_eq(s: &Speaker) {
    let Some(eq) = &s.custom_eq else {
        println!("{}", tr("égaliseur inconnu", "EQ unknown"));
        return;
    };
    if s.preset != Some(Preset::Custom) {
        let preset = s.preset.map_or("?", Preset::label);
        println!(
            "{}",
            trf!(
                "(préréglage actuel : {preset}, l'égaliseur ne s'applique qu'en Custom)",
                "(current preset: {preset}, the EQ only applies in Custom)"
            )
        );
    }
    for (i, (hz, gain)) in EQ_BANDS_HZ.iter().zip(eq.gains).enumerate() {
        let freq = if *hz >= 1000 { format!("{} kHz", hz / 1000) } else { format!("{hz} Hz") };
        println!("  {}  {freq:>7}  {gain}", i + 1);
    }
}

fn print_devices(s: &Speaker) {
    let Some(record) = &s.pairing else {
        println!("{}", tr("liste inconnue", "list unknown"));
        return;
    };
    if record.devices.is_empty() {
        println!("{}", tr("aucun appareil mémorisé", "no paired device"));
    }
    for d in &record.devices {
        println!("  {}  {}", d.mac, d.name);
    }
}

fn watch(client: &mut Client, json: bool) -> Result<()> {
    client.send(&Request::Subscribe)?;
    let mut last: Option<Snapshot> = None;
    loop {
        let Message::Snapshot(snapshot) = client.recv()? else { continue };
        if json {
            println!("{}", serde_json::to_string(&snapshot)?);
        } else if last.as_ref() != Some(&snapshot) {
            print_status(&snapshot);
            println!();
        }
        last = Some(snapshot);
    }
}
