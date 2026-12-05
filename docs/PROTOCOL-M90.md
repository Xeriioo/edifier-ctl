# Edifier M90 — BLE control protocol

Sources, by confidence:
- **[APK]** EDIFIER ConneX 1.0.32 (`com.edifier.edifierconnex`, versionCode 73), decompiled with jadx (`re/jadx/`). Class paths are given relative to `com/edifier/`.
- **[KO]** kralonur/edifier-speakers-ble `docs/edifier-m90-ble.md` (MIT): hardware-observed captures, M90 firmware 2.5.1.
- **[HW]** Our own captures on an M90 (firmware 2.5.1). Addresses and device names in them are replaced by placeholders.

Status per command: ✅ observed on hardware ([KO] or [HW]), 📦 APK only (encoding known, never sent to an M90), ⚠️ dangerous.

## 1. Transport

| Item | Value | Src |
|---|---|---|
| Advertised name | `EDIFIER BLE` | HW |
| Advertised service UUID (search) | `00004503-0000-1000-8000-00805f9b34fb` | APK products.json, HW |
| GATT service | `48094503-1a48-11e9-ab14-d663bd873d93` (`"4809" + flag + "-1a48-…"`) | APK `lib_connect/connect/ble/BoxBleManager` |
| Notify (speaker → host) | `48090001-1a48-11e9-ab14-d663bd873d93`, CCCD `0x2902` | APK |
| Write (host → speaker) | `48090002-1a48-11e9-ab14-d663bd873d93`, write-without-response preferred | APK |
| Manufacturer ID in ADV | `2016` (`0x07E0`). Last byte of the mfr data = encryption code, second-to-last = protocol ("BLE") version | APK `BLEManager` L190 |
| Pairing/bonding | none required, no handshake/auth | APK, KO |
| Concurrency | one control link at a time: the phone app must be disconnected | KO |
| USB control | **not viable for M90**: `CommandUsage`/`CommandUsagePage` empty in the product catalogue. The USB-C port (Jieli `2d99:a137`, UAC + 2 HID interfaces) only enumerates while the speaker is **on the USB input**, so it cannot control the speaker on optical/HDMI/BT | APK `products.json`, HW 2026-12-05 |

Other Edifier products have a USB HID control channel (report ID 46 = send, 47 = recv, 64-byte packets, payload XOR `0xA5`). It is **not** used for the M90 (`lib_connect/connect/usb/USBManager`).

## 2. Frame (protocol version 2)

```
host → speaker : AA <app> <op> <len_hi> <len_lo> <payload…> <sum>
speaker → host : BB <app> <op> <len_hi> <len_lo> <payload…> <sum>      (reply / unsolicited)
                 CC <app> <op> …                                       (some setter ACKs)
sum = (Σ all preceding bytes) & 0xFF
app = 0xEC (main set) | 0xED (extended set, e.g. Sub Out)
```
- The receiver checks header ∈ {BB, CC}, then `app` == the expected app code, then length (`len + 6 == frame size`), then the checksum (`lib_connect/manager/CommandManager.checkCommand`).
- **Payload obfuscation**: if ADV encryption byte == `0x10`, every payload byte is XORed with `0xA5` in both directions (`CommandManager.encryptionPayload`, `enums/EncryptionCode`). The M90 has not been seen using it ([KO] frames are plaintext), but support it anyway since it costs nothing.
- Protocol v1 (old products): `AA <len> <op> <payload> <crc16 = Σ + 0x2019>`. Not used by the M90.

## 3. Capability bitmap (`EC D8`)

M90 reply [KO], 29 bytes:
`00 00 01 04 01 01 00 00 00 02 01 01 0A 48 00 00 00 20 00 03 84 20 41 91 00 00 20 00 10`

Decoded with `lib_connect/model/D8Bean`:

| Byte | Val | Meaning |
|---|---|---|
| b1 | 00 | no battery |
| b2 / b3 | 01 / 04 | name query, name set with a 35-byte limit |
| b4 / b5 | 01 / 01 | MAC query, version query |
| b6 / b7 / b8 | 00 | **no** A2DP-disconnect, BT re-pair, or no-audio auto-off (`D6`/`D7`) |
| b9 | 02 | timed power-off supported |
| b10 / b11 | 01 / 01 | power-off command, manual link |
| b12 | 0A | OTA over BLE (Android + iOS) |
| b13 | **48** | EQ profile id 72 (§5) |
| b17 | 20 | bit5 factory reset supported |
| b19 | 03 | bit0 input source, bit1 volume |
| b20 | 84 | bit2 Hi-Res status, bit7 multipoint ("one drag two") |
| b21 | 20 | bit5 prompt-tone set |
| b22 | 41 | bit0 HD audio codec, **bit6 Bluetooth pairing record** |
| b23 | 91 | bit0 power saving, bit4 line Hi-Res, **bit7 sound-channel setting** |
| b26 | 20 | **bit5 power-on volume memory** |
| b28 | 10 | bit4 Sub Out (bass out) |

The full bit map of every byte is in `D8Bean` (B0, B12, B15, B17–B29). Port it 1:1 into `edifier-proto` so that the UI can be capability-driven.

## 4. Commands relevant to the M90

Opcode names come from `lib_connect/constant/CommandIndex` and `lib_edifier_device/config/CommandIndex`.

| Op | Name (APK) | Request payload | Reply payload | St |
|---|---|---|---|---|
| EC 66 | device_volume_query | — | `<max=0x32> <cur>` | ✅ |
| EC 67 | device_volume_set | `<0..50>` | `<max> <cur>` | ✅ |
| EC 61 | input_source_query | — | `<group=1D> <src>` | ✅ |
| EC 62 | input_source_set | `<group> <src>` (+ optional `<chGroup> <ch>`) | `01` | ✅ |
| | | src: BT 01, USB 02, HDMI 03, **Optical 04**, AUX 05 | | |
| EC D5 | eq_query | — | `<preset>` | ✅ |
| EC C4 | eq_set | `<preset>`: Classic 00, Monitor 01, Dynamic 02, Custom 03 | `01` | ✅ |
| EC 43 | custom_eq_query | — | `10 09` + 9 × `<idx> <f_hi> <f_lo> <gain>` + `<u32 LE time> <utf8 name>` | ✅ |
| EC 44 | custom_eq_set | `<idx> <f_hi> <f_lo> <gain>` (gain = dB×2+6, 0x00..0x0C) | `01` | ✅ |
| EC 45 | custom_eq_reset | — | ? | 📦 |
| EC 46 | custom_eq_switch | ? | ? | 📦 |
| EC 47 | custom_eq_name_set | `<u32 LE unix time> <utf8 name>` | | ✅ |
| ED 13 | sub_out_query | — | `00 <lvl>` | ✅ |
| ED 14 | sub_out_set | `00 <lvl>`: Low 0, Med 1, High 2 | | ✅ |
| EC 7C | one_to_two_query (multipoint) | — | `00 <0/1>` | ✅ |
| EC 7D | one_to_two_set | `<idx=00> <0/1>` | | ✅ |
| EC AD | bluetooth_pair_log (pairing record) | — | `<maxConn> <count>` + N × `<len> <name: len-6 bytes utf8> <mac:6>` | ✅ read |
| EC AE | connect_bluetooth_by_mac | `<mac:6>` (byte order as listed by `EC AD`) | `<status>`: 02 in progress, then 01 connected, 00 failed, 03 disable HD codec first, 04 enable multipoint first | ✅ |
| EC AF | disconnect_bluetooth_by_mac | `<mac:6>` | `01` | ✅ |
| EC B0 | delete_log_by_mac | `<mac:6>` | `01` → re-query AD | 📦 |
| EC BB | sound_setting_query (AudioChannelConfig) | — | `<group> <channel>` | ✅ |
| EC BC | sound_setting_set | `<group> <channel>`: group 4 = 1 right speaker is master / 2 left is master; group 5 = 1 L, 2 stereo, 3 R | | ✅ group 4, reply `01` |
| EC 1B | PowerOnVolumeMemoryQuery | — | `<group> <mode>` | ✅ |
| EC 1C | PowerOnVolumeMemorySet | `<group> <mode>`: 1 = restore the same volume, 0 = clamp to a range | echo `<group> <mode>` (not `01`) | ✅ |
| EC B1 / B2 | saving_mode q/s | — / `<0/1>` | `<0/1>` | ✅ |
| EC D3 | time_off_query | — | `<min u16 BE>` | ✅ |
| EC D1 | time_off_set | `<min u16 BE>` | CC ACK | ✅ |
| EC D2 | time_off_cancel | — | CC ACK | ✅ |
| EC 86 / 87 | tip_beep q/s (prompt tone) | — / `<idx=02> <type=01> <0/1>` | `02 <state>` | ✅ |
| EC C9 / CA | name q/s | — / utf8 ≤ 35 B | | ✅ |
| EC C6 | version_query | — | 3 bytes `maj min patch` | ✅ |
| EC C8 | mac_query | — | 6 bytes (Classic BD_ADDR) | ✅ |
| EC C3 | a2dp_query | — | state | ✅ |
| EC 68 | phone_audio_decoding_query | — | `00` std, `04` wireless Hi-Res, `05` wired Hi-Res | ✅ |
| EC 91 / 92 | HD audio codec q/s | — / `0E <mode> FF` | `0E <mode>` | ⚠️ the write can drop the link |
| EC C2 | avrcp_set | `00` play, `01` pause, `04` next, `05` prev | — | ✅ |
| EC 77 | time_calibration_set | time array | | 📦 (b20/b21/b26 not set on M90, so likely unused) |
| EC CE | shutdown | — | — (the link drops ~0.35 s later) | ✅ ⚠️ powers the speaker off |
| EC 07 | device_reset | — | | ⚠️ factory reset, never automate |
| EC C7 | clear_pairing_record | — | | ⚠️ |

Not supported on the M90 according to D8 (do not send): LED `F7`/`F8`, no-audio auto-off `D6`/`D7`, BT repair `CF`, A2DP disconnect `CD`, smart light `84`/`85`, LDAC `48`/`49`.

## 5. EQ profile 0x48 (M90)

`lib_edifier_device/config/ProtocolConfigurations`:
- presets (case 72): 0 Classic 经典, 1 Monitor 监听, 2 Dynamic 动态, 3 Custom 自定义
- custom EQ group 16 (`0x10`): 9 bands, gain −3.0…+3.0 dB in 0.5 dB steps, **frequencies fixed** (not adjustable), no Q.
  Centres [KO]: 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz.

## 6. Hardware observations [HW] 2026-12-03 (fw 2.5.1)

The read-only probe (`re/probe.py`) answered every query. Notable replies:
- ADV manufacturer data (company `0x07E0`): `00 11 22 33 44 55 02 00` = Classic MAC + protocol v2 + encryption 0 (plaintext).
- `EC AD`: `02 00 0a 54 65 73 74 66 55 44 33 22 11` = max 2, byte1 = 0 (probably the *connected* count, since one entry follows), entry `"Test"` + mac `66 55 44 33 22 11` (byte order TBD).
- `EC BB`: `04 01` = group 4, right speaker is master (option 02 = left speaker is master).
- `EC 1B`: `00 00` = group 0, mode "range" (01 = restore the same volume).
- `EC 43`: `10 09` + 9 × `idx f_hi f_lo gain`, freqs 62/125/250/500/1k/2k/4k/8k/16k, no name/date trailer when never named.
- `EC D8`: identical to [KO].

**Unsolicited frames** (`re/listen.py`, remote control): same format as the query replies, `BB EC <op>`:
- volume: `66` with `<max> <cur>`, about one frame per step, values often sent twice (dedupe);
- input change: `61` (`1D 04` optical, `1D 03` HDMI), then `68` (decoding) and `D5` (preset);
- preset change: `D5 <preset>`;
- no frame for mute (or the remote has no mute).
So the state can be kept in sync push-style; poll only as a safety net.

**Setter tests 2026-12-05** (through `edifierd`, each write followed by a read-back and a restore):
- `EC 44`: bands 1–8 at +0.5 dB then 0, band 4 at +3 and −3 dB: every read-back (`EC 43`) matches. Reply `01`.
- `EC 1C`: range → restore → range, confirmed by a full re-read. The reply echoes the payload (`bb ec 1c 00 02 00 01`) instead of a one-byte ack, so `00 00` must not be read as a refusal.
- `EC BC`: `04 02` (left master) then `04 01`, reply `01`; channels swap immediately, the link stays up.
- `EC AE` with a paired phone's MAC as listed by `EC AD`: reply `02`, then `EC AD` reports 1 connected device, then `01` (success; the status meanings come from the ConneX app's pairing screen). With the speaker on the optical input the phone dropped the link a few seconds later.
- On the Bluetooth input (2026-12-05): switching to it reconnects the last phone by itself; `EC AE` then answers `04` (one device already connected, multipoint off). `EC AF` answers `01` and `EC AD` drops to 0 connected within a second; `EC AE` from there answers `02` then `01` and the phone stays connected. Switching back to optical disconnects the phone.
- `EC CE`: no reply, the BLE link drops ~0.35 s later. After a power-on with the remote, `edifierd` reconnected about 3 s after the speaker started advertising; every setting was kept.

## 7. Open questions

1. Volume step in dB (needs a measurement mic, optional).
2. The idle/sleep behaviour: when does the M90 stop advertising, and what wakes it.
