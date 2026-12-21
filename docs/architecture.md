# Architecture

Kittiwake is a Rust app built with [GPUI](https://www.gpui.rs). Ocellus and Cheep are separate helper programs, so a crash in one of them doesn't take the app down. Both are part of `kittiwake.exe` and are unpacked when they're first needed.

## How a command runs

1. **Listen.** The microphone's sound goes to Cheep, which returns the words so far.
2. **Start early.** If the sentence begins with apps or well-known sites, Ocellus opens them right away, up to the first part that isn't just opening something.
3. **Guess.** At a short pause, Ocellus tries to plan what was said so far. If it's more than a direct command, or its first target isn't on the screen, the AI starts thinking. If you go on talking, that answer is dropped and it starts over, at most five times.
4. **Commit.** After 0.8 seconds of quiet, the command is final. If the guess was about the same words, its answer is used.
5. **Act.** The AI answers with steps in words, such as "click the 'Add to cart' button under Lumen View 24". Ocellus finds each thing and does the step.
6. **Check.** The AI hears what came of the steps and gets a new picture, until it's done.

Every request to Ocellus has a number that comes back in all its answers. Answers to requests that no longer matter are ignored.

### Timing

Ocellus doesn't wait a fixed time between steps. It goes on as soon as the next thing is there. If that thing only appeared while Ocellus was waiting, it has to stand still for 0.2 seconds first, because a click on a window that's still sliding in is lost. A menu that didn't open is clicked once more.

## Code map

| File | Purpose |
|---|---|
| `src/main.rs` | App setup, windows, preview flags, one Kittiwake at a time |
| `src/tray.rs` | The gull icon next to the clock and its menu |
| `src/overlay.rs` | The overlay and the tab, which clicks pass through, demo timelines |
| `src/overlay/task.rs` | What happens with what you say: listening, planning, asking, doing |
| `src/ears.rs`, `src/mic.rs` | Cheep's helper process, when you start and stop talking; the microphone |
| `src/hands.rs` | Ocellus' helper process, what each step is called |
| `src/brain.rs` | The AI: reading its answers, asking before something risky, what goes to it |
| `src/brain/guide.md` | What the AI is told |
| `src/brain/link.rs`, `src/brain/talk.rs` | Which AIs can be used and signing in; talking to each |
| `src/memory.rs`, `src/remembered.rs` | Your apps, names and tags; the Memory window |
| `src/fetch.rs` | Downloading and checking models, starting helper programs |
| `src/diary.rs` | The log |
| `src/prefs.rs`, `src/specs.rs` | Choices and recommendations; hardware detection |
| `src/setup.rs`, `src/settings.rs`, `src/launcher.rs` | The setup, settings and developer controls windows |
| `src/win32.rs` | Everything that talks to Windows directly |
| `src/text_input.rs` | The tab's text field |
| `src/theme.rs`, `src/motion.rs`, `src/widgets.rs`, `src/assets.rs` | Colours and type, springs, buttons and menus, generated artwork |
| `src/mock_app.rs` | The made-up photo editor in the demos |
| `cheep/` | Source of the Cheep helper |
| `bin/` | The helper programs that go into `kittiwake.exe`, made by `scripts/helpers.ps1` |
| `build.rs`, `assets/` | Checks for the helpers; puts the icon and version into `kittiwake.exe` |

## Files on disk

All in `%LOCALAPPDATA%\Kittiwake`:

| File | Contents |
|---|---|
| `settings.json` | Your choices |
| `memory.json` | Names and tags |
| `instructions.txt` | Your instructions for the AI |
| `log.txt` | What each command did and when. Times before 0 happened while you were still talking |
| `ocellus\`, `cheep\` | The helper programs and their models |

The Ocellus model is downloaded from one fixed version on Hugging Face and checked against the checksum in `src/hands.rs`.
