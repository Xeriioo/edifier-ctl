# edifier-ctl

[![CI](https://github.com/Xeriioo/edifier-ctl/actions/workflows/ci.yml/badge.svg)](https://github.com/Xeriioo/edifier-ctl/actions/workflows/ci.yml)

Control an **Edifier M90** from Linux over Bluetooth LE, without the ConneX phone app.

<img src="docs/screenshot.png" width="360" alt="The edifier window: volume, source, preset, equaliser">

- volume, input, preset, 9-band custom EQ, Sub Out level
- power saving, timed power-off, power-on volume, multipoint, prompt tones
- tray icon (StatusNotifierItem): click to open, scroll for volume
- `edifctl` command line, for scripts and key bindings

The interface is in English, or French when the system language is French.

## How it works

The speaker accepts a single BLE connection, so a user service, `edifierd`, keeps it and the
window and CLI talk to it over a Unix socket. Changes made with the remote show up live.

The protocol is documented in [`docs/PROTOCOL-M90.md`](docs/PROTOCOL-M90.md).

## Install

Needs Linux with BlueZ.

**From a release** (x86_64, glibc 2.39 or newer: Arch, Fedora 40+, Ubuntu 24.04+, Debian 13+):
download the archive from [Releases](https://github.com/Xeriioo/edifier-ctl/releases), then

```sh
tar xzf edifier-ctl-*-x86_64-linux.tar.gz
./edifier-ctl-*-x86_64-linux/script/install.sh
```

Archives are built by GitHub Actions and come with a build provenance attestation:
`gh attestation verify edifier-ctl-*.tar.gz --repo Xeriioo/edifier-ctl`.

**From source**, with a Rust toolchain (the version is pinned in `rust-toolchain.toml`):

```sh
./script/install.sh
```

Either way, `edifierd`, `edifctl` and `edifier` go to `~/.local/bin` and the `edifierd` user
service is enabled. `./script/uninstall.sh` removes everything.

## CLI

```sh
edifctl              # status
edifctl vol 20       # 0–50, or +2 / -2
edifctl input optical
edifctl preset custom
edifctl eq 1 +1.5    # band 1 (62 Hz), in dB
edifctl watch        # follow changes (--json for scripts)
```

`edifctl --help` lists the rest. Power-off, channel swap and forgetting a device need `--yes`.
Factory reset and clearing pairings are deliberately not exposed.

## Limits

- In standby the speaker turns its Bluetooth off; `edifierd` reconnects once it wakes up.
- While `edifierd` is connected, the phone app cannot connect: `systemctl --user stop edifierd`.
- Only tested on an M90 (firmware 2.5.1).

## License

MIT. Not affiliated with Edifier.
