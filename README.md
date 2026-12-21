# Kittiwake

Control your Windows PC by talking or typing. Say what you want done, and Kittiwake does it with the real mouse and keyboard while you watch.

A kittiwake is a small gull that's named after its own call.

![Kittiwake at work in a made-up photo editor: the blue tab at the top reads 'Exporting for web' next to a stop button, while Kittiwake's own blue cursor clicks the File menu.](docs/pictures/do.webp)

*From the built-in demo. The photo editor is made up and the steps play from a script.*

## How it works

Three parts work together:

| Part | Job | Runs on |
|---|---|---|
| **[Cheep](https://huggingface.co/Sealresearch/cheep)** | Turns speech into text | Your processor |
| **[Ocellus](https://github.com/sealresearch/ocellus)** | Finds things on the screen, clicks and types | Your graphics card |
| **The AI you already have** (optional) | Plans what takes more than a direct command | Claude, ChatGPT, an API key or a local model |

Ocellus handles direct commands like `click Save` or `open Notepad and type hello` by itself. `Put the cheapest one in my cart` goes to the AI, which plans the steps for Ocellus to carry out.

## Features

- **Acts while you talk.** Apps and well-known sites open as soon as you name them, and the AI starts planning at your first short pause.
- **Asks first.** It checks with you before it sends, buys, posts or deletes something you didn't clearly ask for.
- **Easy to stop.** Press Stop, hold Esc or move the mouse.
- **Remembers your names.** `When I say web, open Helium` works, and you can tag icons that have no text.
- **Shows as well as does.** It can answer a question, or circle what you're looking for.

![Kittiwake teaching in the same demo: a green note points an arrow at the Quick Selection tool, a dashed blue circle marks the blossoms, and a second note explains the next step.](docs/pictures/teach.webp)

## Requirements

- 64-bit Windows. So far it has only been tried on Windows 11.
- An NVIDIA RTX 30 series card or newer, for Ocellus.
- A processor with AVX-512 (AMD Zen 4, Intel Sapphire Rapids or newer), for voice. Without it you can still type.

## Getting started

1. Download the zip from [Releases](https://github.com/sealresearch/kittiwake/releases/latest), unzip it anywhere and start `kittiwake.exe`. The program isn't signed yet, so Windows may warn you the first time.
2. Setup downloads Ocellus (379 MB) and Cheep (151 MB), and lets you choose an AI and a shortcut.
3. Press **Ctrl + Shift + Space** and say what you want.

The tab at the top of the screen is where you type. The gull icon next to the clock opens settings and your memory, and quits Kittiwake. Right-clicking the tab opens settings too.

### Building it yourself

You need Rust 1.100 or newer; `rust-toolchain.toml` picks the right version.

```powershell
git clone https://github.com/sealresearch/kittiwake.git
cd kittiwake
./scripts/helpers.ps1   # once: gets bin\ocellus.exe and builds bin\cheep.exe
cargo run --release
```

## Documentation

| Page | About |
|---|---|
| [Using Kittiwake](docs/usage.md) | Commands, names and tags, choosing an AI, settings |
| [Privacy and safety](docs/privacy-and-safety.md) | What leaves your PC, when it asks, anti-cheat software |
| [Architecture](docs/architecture.md) | How a command runs, code map, files on disk |
| [Design](docs/design.md) | Colours, type and everything that appears on screen |
| [Development](docs/development.md) | Flags, tests, the helper programs, making a release |

## Status

Kittiwake is an early version, 0.1.0, made by one person.

| Works | Not yet |
|---|---|
| Voice, typing and the shortcut | Cheep on the graphics card, Windows speech |
| Claude and ChatGPT through your own login | Signing in with Gemini (an API key is supported) |
| Approval, names, tags, speed and instructions | Trying API keys and local models with a real service; they've only been tested against a stand-in server |

Ocellus picks the right target in about 83% of its own test tasks, and it can click something similar when the thing you named isn't there. Don't rely on it for anything you can't undo.

## Licence

[Apache-2.0](LICENSE). Parts by others are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
