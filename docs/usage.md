# Using Kittiwake

## Where things are

- **The tab** at the top of the screen is where you type, and where Kittiwake shows what it's doing. Drag it to the left, centre or right.
- **The gull icon** next to the clock: click it for settings, right-click it for settings, memory and Quit Kittiwake. Windows may tuck it behind the arrow by the clock; drag it out to keep it in sight.
- Right-clicking the tab opens settings too, and so does starting Kittiwake a second time. Only one runs at a time.

## Giving a command

Press **Ctrl + Shift + Space**, click the mic, or type in the tab at the top of the screen. Your words appear while you talk. The command ends when you're quiet for 0.8 seconds or press the shortcut again.

To stop, press Stop, hold Esc or move the mouse. If something doesn't work, a note says why and your words go back into the tab.

### Direct commands

Ocellus does these by itself, without an AI:

- click, double-click, right-click, hold, point at, drag
- scroll, also until something shows
- type and press keys
- wait
- open an app or a site

You can join them: `open Notepad and type hello`.

### Everything else

Anything that takes looking, choosing, writing or remembering goes to the AI you chose, such as `answer Maya that I can make it` or `what does this error mean?`. So does a direct command that fails because something can't be found.

A conversation goes on for 10 minutes after your last command, so `and now the second one` works.

## Apps, names and tags

**Apps.** Kittiwake reads the list of apps in your Start menu, so `open helium browser` opens Helium, even with a typo. An app that's already open comes to the front. If a button on the screen has the same name, as with "settings", the button goes first. Say `open the settings app` for the app.

**Your own names.** Say `when I say web, open Helium` or `web means Helium`. This works for other things too: `my tunes means the liked songs playlist`. `forget web` removes it.

**Tags.** These are for icons without text. Type `tag this as render button`, press Enter and click the icon. From then on, `click the render button` finds it. If the icon's look changes, for example with another theme, you may have to tag it again.

Settings > Memory shows all your names and tags.

## Choosing an AI

| Choice | How | Good to know |
|---|---|---|
| Claude | Through Claude Code, with the plan you sign in with there | Uses Opus 5.5 |
| ChatGPT | Through Codex, with the plan you sign in with there. `CODEX_HOME` picks another login | Uses gpt-6.1-terra, or gpt-6.2-sol with Speed on Careful |
| API key | From OpenRouter, OpenAI or Gemini. Copy it and click Paste key | You pay per use |
| Local model | Ollama or LM Studio, the first model it has | The model must be able to see pictures |

For Claude and ChatGPT, Kittiwake starts the Claude Code or Codex program that you installed and signed in to yourself. It never sees your password or your sign-in. Whether your plan allows this use is up to Anthropic's and OpenAI's terms; an API key is the safe choice if you're not sure.

## Settings

| Setting | What it does |
|---|---|
| Speed | Careful thinks longer and checks every result. Balanced checks when Ocellus wasn't sure about a step. Fast trusts the plan. |
| Screenshots | Whether the AI gets pictures of your screen. Without them it can only use what it knows by heart. |
| Instructions | A text file of your own that the AI reads at the start of every conversation. |
| Memory | Your names and tags. |

## How fast it is

A direct command starts in well under a second. Each time the AI thinks takes about 1 to 1.5 seconds. Thinking starts at your first short pause, so part of that time passes while you're still talking.

Ocellus, Cheep and the AI's program load with the first command and close after 10 minutes without one.
