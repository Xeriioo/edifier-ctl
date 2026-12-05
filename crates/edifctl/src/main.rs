//! `edifctl`: command-line control of the speaker through `edifierd`.
//!
//! Meant for scripts and key bindings, e.g. in Hyprland:
//! `bind = , XF86AudioRaiseVolume, exec, edifctl up`.

use std::process::ExitCode;

use anyhow::{Context as _, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use edifier_core::ipc::{Client, Message, Request};
use edifier_core::proto::model::{
    EQ_BANDS_HZ, EqGain, Input, Mac, MasterSide, Playback, PowerOnVolume, Preset, SubOut, Volume,
};
use edifier_core::{AutoOff, Change, Snapshot, Speaker, text};

#[derive(Debug, Parser)]
#[command(version, about = "Contrôle de l'enceinte Edifier via edifierd")]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// État complet (commande par défaut)
    Status {
        /// Sortie JSON, pour les scripts
        #[arg(long)]
        json: bool,
    },
    /// Affiche ou règle le volume (0–50) : `vol 20`, `vol +3`, `vol -3`
    #[command(alias = "volume")]
    Vol {
        #[arg(allow_hyphen_values = true)]
        level: Option<String>,
    },
    /// Monte le volume
    Up {
        #[arg(default_value_t = 1)]
        step: u8,
    },
    /// Baisse le volume
    Down {
        #[arg(default_value_t = 1)]
        step: u8,
    },
    /// Change l'entrée
    Input {
        source: InputArg,
    },
    /// Change le préréglage sonore
    Preset {
        preset: PresetArg,
    },
    /// Égaliseur personnalisé : sans argument affiche les bandes, `eq 2 +1.5` règle une bande,
    /// `eq flat` remet tout à 0
    Eq {
        #[arg(allow_hyphen_values = true, num_args = 0..=2)]
        args: Vec<String>,
    },
    /// Niveau de la sortie caisson de basses
    Sub {
        level: SubArg,
    },
    /// Connexion de deux sources Bluetooth à la fois
    Multipoint {
        state: OnOff,
    },
    /// Mode économie d'énergie
    PowerSave {
        state: OnOff,
    },
    /// Bips de l'enceinte
    Tone {
        state: OnOff,
    },
    /// Volume à l'allumage : `restore` reprend le dernier volume, `range` le borne
    PowerOnVolume {
        mode: PowerOnArg,
    },
    /// Arrêt programmé en minutes, ou `off`
    AutoOff {
        minutes: String,
    },
    /// Renomme l'enceinte (35 octets max)
    Name {
        name: String,
    },
    /// Enceinte maître (câblage gauche/droite)
    Channel {
        side: SideArg,
        #[arg(long)]
        yes: bool,
    },
    /// Appareils Bluetooth mémorisés
    Devices,
    /// Connecte un appareil mémorisé
    Connect {
        mac: String,
    },
    /// Déconnecte un appareil mémorisé
    Disconnect {
        mac: String,
    },
    /// Oublie un appareil mémorisé
    Forget {
        mac: String,
        #[arg(long)]
        yes: bool,
    },
    Play,
    Pause,
    Next,
    Prev,
    /// Éteint l'enceinte (elle ne pourra pas être rallumée en BLE)
    PowerOff {
        #[arg(long)]
        yes: bool,
    },
    /// Relit tout l'état depuis l'enceinte
    Refresh,
    /// Affiche chaque changement d'état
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

impl From<OnOff> for bool {
    fn from(v: OnOff) -> Self {
        matches!(v, OnOff::On)
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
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
        Cmd::Up { step } => Change::VolumeBy(i8::try_from(step).context("pas trop grand")?),
        Cmd::Down { step } => Change::VolumeBy(-i8::try_from(step).context("pas trop grand")?),
        Cmd::Input { source } => Change::Input(match source {
            InputArg::Bt => Input::Bluetooth,
            InputArg::Usb => Input::Usb,
            InputArg::Hdmi => Input::Hdmi,
            InputArg::Optical => Input::Optical,
            InputArg::Aux => Input::Aux,
        }),
        Cmd::Preset { preset } => Change::Preset(match preset {
            PresetArg::Classic => Preset::Classic,
            PresetArg::Monitor => Preset::Monitor,
            PresetArg::Dynamic => Preset::Dynamic,
            PresetArg::Custom => Preset::Custom,
        }),
        Cmd::Eq { args } => match args.as_slice() {
            [] => {
                print_eq(&connected(&mut client)?);
                return Ok(());
            }
            [flat] if flat == "flat" => Change::EqBands([EqGain::FLAT; 9]),
            [band, db] => parse_band(band, db)?,
            _ => bail!("usage : `edifctl eq`, `edifctl eq <bande 1-9> <dB>` ou `edifctl eq flat`"),
        },
        Cmd::Sub { level } => Change::SubOut(match level {
            SubArg::Low => SubOut::Low,
            SubArg::Medium => SubOut::Medium,
            SubArg::High => SubOut::High,
        }),
        Cmd::Multipoint { state } => Change::Multipoint(state.into()),
        Cmd::PowerSave { state } => Change::PowerSave(state.into()),
        Cmd::Tone { state } => Change::PromptTone(state.into()),
        Cmd::PowerOnVolume { mode } => Change::PowerOnVolume(match mode {
            PowerOnArg::Restore => PowerOnVolume::Restore,
            PowerOnArg::Range => PowerOnVolume::Range,
        }),
        Cmd::AutoOff { minutes } if minutes == "off" => Change::AutoOff(None),
        Cmd::AutoOff { minutes } => {
            Change::AutoOff(Some(minutes.parse().context("nombre de minutes ou `off` attendu")?))
        }
        Cmd::Name { name } => Change::Name(name),
        Cmd::Channel { side, yes } => {
            confirm(yes, "inverser l'enceinte maître change le canal joué par chaque enceinte")?;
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
            confirm(yes, "l'appareil devra être appairé à nouveau")?;
            Change::ForgetPaired(parse_mac(&mac)?)
        }
        Cmd::Play => Change::Playback(Playback::Play),
        Cmd::Pause => Change::Playback(Playback::Pause),
        Cmd::Next => Change::Playback(Playback::Next),
        Cmd::Prev => Change::Playback(Playback::Previous),
        Cmd::PowerOff { yes } => {
            confirm(yes, "l'enceinte ne pourra être rallumée qu'à la télécommande ou au bouton")?;
            Change::PowerOff
        }
        Cmd::Refresh => {
            client.refresh()?;
            return Ok(());
        }
        Cmd::Watch { json } => return watch(&mut client, json),
    };
    client.apply(change)?;
    Ok(())
}

fn connected(client: &mut Client) -> Result<Speaker> {
    let snapshot = client.get()?;
    if !snapshot.link.is_connected() {
        bail!("enceinte non connectée : {}", text::link(snapshot.link).to_lowercase());
    }
    Ok(snapshot.speaker)
}

fn confirm(yes: bool, consequence: &str) -> Result<()> {
    if !yes {
        bail!("{consequence} ; relancez avec --yes pour confirmer");
    }
    Ok(())
}

fn parse_volume(level: &str) -> Result<Change> {
    let bad = || format!("volume invalide « {level} » : attendu 0–50, +N ou -N");
    if level.starts_with(['+', '-']) {
        return Ok(Change::VolumeBy(level.parse().with_context(bad)?));
    }
    let n: u8 = level.parse().with_context(bad)?;
    Ok(Change::Volume(Volume::new(n).with_context(bad)?))
}

fn parse_band(band: &str, db: &str) -> Result<Change> {
    let band: usize = band.parse().context("bande attendue entre 1 et 9")?;
    if !(1..=9).contains(&band) {
        bail!("bande attendue entre 1 et 9");
    }
    let db: f32 = db.replace(',', ".").parse().context("gain en dB attendu, ex. -1.5")?;
    let half = (db * 2.0).round();
    #[allow(clippy::cast_possible_truncation)] // range-checked just below
    let gain = ((half - db * 2.0).abs() < 1e-3).then(|| EqGain::from_half_db(half as i8)).flatten();
    let gain = gain.context("gain attendu entre -3 et +3 dB, par pas de 0,5")?;
    Ok(Change::EqBand { band: band - 1, gain })
}

fn parse_mac(text: &str) -> Result<Mac> {
    let bytes: Vec<u8> = text.split(':').map(|b| u8::from_str_radix(b, 16)).collect::<Result<_, _>>()?;
    let bytes: [u8; 6] = bytes.try_into().ok().context("adresse attendue au format AA:BB:CC:DD:EE:FF")?;
    Ok(Mac(bytes))
}

fn on_off(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "activé",
        Some(false) => "désactivé",
        None => "?",
    }
}

fn print_status(snapshot: &Snapshot) {
    let s = &snapshot.speaker;
    let name = s.name.as_deref().unwrap_or("Enceinte Edifier");
    println!("{name} — {}", text::link(snapshot.link).to_lowercase());
    if let Some(address) = &snapshot.address {
        println!("  Adresse BLE      {address}");
    }
    if s == &Speaker::default() {
        return;
    }
    let opt = |v: Option<String>| v.unwrap_or_else(|| "?".into());
    println!("  Firmware         {}", opt(s.firmware.map(|f| f.to_string())));
    println!("  Volume           {}/{}", opt(s.volume.map(|v| v.get().to_string())), Volume::MAX);
    println!("  Entrée           {}", opt(s.input.map(|i| text::input(i).to_owned())));
    println!("  Préréglage       {}", opt(s.preset.map(|p| p.label().to_owned())));
    println!("  Sortie caisson   {}", opt(s.sub_out.map(|l| text::sub_out(l).to_owned())));
    println!("  Multipoint       {}", on_off(s.multipoint));
    println!("  Économie énergie {}", on_off(s.power_save));
    println!("  Bips             {}", on_off(s.prompt_tone));
    let pov = s.power_on_volume.map(|m| match m {
        PowerOnVolume::Restore => "dernier volume".to_owned(),
        PowerOnVolume::Range => "borné".to_owned(),
    });
    println!("  Volume allumage  {}", opt(pov));
    let off = s.auto_off.map(|a| match a {
        AutoOff::Disabled => "désactivé".to_owned(),
        AutoOff::In(m) => format!("dans {m} min"),
    });
    println!("  Arrêt programmé  {}", opt(off));
    let master = s.channel.map(|c| match c {
        MasterSide::Right => "droite".to_owned(),
        MasterSide::Left => "gauche".to_owned(),
    });
    println!("  Enceinte maître  {}", opt(master));
}

fn print_eq(s: &Speaker) {
    let Some(eq) = &s.custom_eq else {
        println!("égaliseur inconnu");
        return;
    };
    if s.preset != Some(Preset::Custom) {
        println!(
            "(préréglage actuel : {}, l'égaliseur ne s'applique qu'en Custom)",
            s.preset.map_or("?", Preset::label)
        );
    }
    for (i, (hz, gain)) in EQ_BANDS_HZ.iter().zip(eq.gains).enumerate() {
        let freq = if *hz >= 1000 { format!("{} kHz", hz / 1000) } else { format!("{hz} Hz") };
        println!("  {}  {freq:>7}  {gain}", i + 1);
    }
}

fn print_devices(s: &Speaker) {
    let Some(record) = &s.pairing else {
        println!("liste inconnue");
        return;
    };
    if record.devices.is_empty() {
        println!("aucun appareil mémorisé");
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
