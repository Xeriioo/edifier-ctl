# edifier-ctl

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

Needs Linux with BlueZ and a Rust toolchain (pinned in `rust-toolchain.toml`).

```sh
./script/install.sh
```

This builds in release mode, installs `edifierd`, `edifctl` and `edifier` to `~/.local/bin`,
and enables the `edifierd` user service. `./script/uninstall.sh` removes everything.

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
