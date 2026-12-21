# Development

## Running

Get the helper programs once (see below), then:

```powershell
cargo run
```

Setup opens the first time, then the tab drops in from the top of the screen. `--controls` adds a window with a button for every state and demo; closing that window quits the app. Only one Kittiwake runs at a time, so quit an installed one first (gull icon by the clock, then Quit Kittiwake).

### Flags

| Flag | Does |
|---|---|
| `--controls` | Open the developer controls |
| `--setup`, `--no-setup` | Show setup again, or skip it |
| `--say "<command>"` | Type a command into the tab and press Enter |
| `--hear <recording.wav>` | Listen to a recording (16 kHz, mono, 16 bit) instead of the microphone |
| `--dry` | Find everything but leave the mouse and keyboard alone, and print what Ocellus and the AI say |
| `--filmable` | Keep the overlay visible in screenshots and recordings. Ocellus then sees it too and can mistake it for what it's looking for |
| `--ocellus-ready` | Show Ocellus as already downloaded |
| `--settings`, `--memory` | Open the settings or Memory window |
| `--menu <id>` | Open a dropdown in setup or settings: `voice`, `ai`, `shortcut`, `speed` |
| `--hud bar\|bar-working\|listening\|working\|task\|mini\|hidden` | Set the tab's state |
| `--demo teach\|doit\|cursor\|tab` | Play a demo |
| `--pieces` | Show every note style, ink and the approval panel |

For example: `cargo run -- --no-setup --dry --say "click Save"`. The demos and `--pieces` draw on a made-up photo editor.

### Environment variables

| Variable | Does |
|---|---|
| `KITTIWAKE_DIR` | Keeps settings, memory and logs in another folder, for tests |
| `OCELLUS_DIR`, `CHEEP_DIR` | Use models you already have |
| `KITTIWAKE_API_URL`, `KITTIWAKE_API_MODEL` | Another server or model for the API key and local choices |

## Tests

```sh
cargo test
```

`cargo test` doesn't touch the screen, mouse or network. Tests that need a model or an AI are off by default:

```sh
HEAR="a.wav;b.wav" cargo test hears_recordings -- --ignored --nocapture      # Cheep
AI=claude PICS="shop.jpg" cargo test tests::talks -- --ignored --nocapture   # or chatgpt, local
```

`--dry` can't show problems with clicking itself, such as a window that isn't ready yet. Try those with the real mouse.

When something is slow or goes wrong, start with `%LOCALAPPDATA%\Kittiwake\log.txt`. It has the time of every step.

## Helper programs

`kittiwake.exe` carries both helpers inside it, so they have to be in `bin/` before it builds. `scripts/helpers.ps1` puts them there:

- **`bin/ocellus.exe`** is version 0.2.0 of the [Ocellus](https://github.com/sealresearch/ocellus) program. The script downloads it from that project's release and checks its checksum. With `-OcellusSource <folder>` it builds it from a checkout instead.
- **`bin/cheep.exe`** is built from `cheep/`, which wraps the [Shearwater](https://github.com/sealresearch/shearwater) engine. Its `.cargo/config.toml` turns on AVX-512; without that it's many times slower.

## Making a release

1. Raise `version` in `Cargo.toml`, and in `cheep/Cargo.toml` if the helper changed.
2. Push a tag like `v0.1.1`. GitHub builds and tests everything on Windows and publishes the zip with its checksum as a release (`.github/workflows/ci.yml`).

Every push to `main` builds the same zip, which you can download from the run's page. To see a few screens of that build, start the `screens` workflow by hand with the run's id (`gh workflow run screens -f run=<id>`). It starts the app on GitHub's machine and takes pictures. That machine has no graphics card, so Windows draws in software there.

## Open points

- **Name.** Kittiwake hasn't been checked for trademarks yet.
- **Signing.** The program isn't signed, so Windows SmartScreen may warn people the first time.
- **AI plans.** Kittiwake starts the official Claude Code and Codex programs, signed in by the user, and never handles their sign-in. Check Anthropic's and OpenAI's terms again before promoting this route widely; API keys are always fine.
- **Pictures.** `docs/` has no pictures of the new logo yet.
