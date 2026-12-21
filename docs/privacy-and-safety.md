# Privacy and safety

## What leaves your PC

Your voice never does: Cheep runs on your own processor. Direct commands that Ocellus carries out aren't sent anywhere either.

When a command goes to an online AI, it gets:

- your words
- the names of your apps, and your own names and tags
- your Instructions
- a picture of the main screen each time it thinks, unless Screenshots is off

The AI starts thinking at a short pause, so it can get this before you're done talking. Its own tools, plug-ins and memory are switched off. With Claude or ChatGPT, Kittiwake starts the program you signed in to yourself and never sees your sign-in. With a local model, all of this stays on your PC. With AI set to None, nothing is sent.

## What stays on your PC

Everything is in `%LOCALAPPDATA%\Kittiwake`, including a small picture of each thing you tag and a log of what each command did. The log has your commands and the steps, but not the text that was typed as a step.

API keys are kept in Windows Credential Manager as "Kittiwake API key".

## When it asks first

Before it sends, posts, buys, orders or deletes something you didn't clearly ask for, a panel under the tab asks.

The AI is told to ask, and Kittiwake checks on it. A click on a button like "Send" or "Delete" waits for you, unless you used that word yourself. A button that costs money always waits.

**Direct commands don't ask.** `click Place order` clicks it.

## When it acts

While you're still talking, Kittiwake only opens apps and well-known sites. Clicking, typing and sending wait until you're finished.

After Win + R and similar shortcuts, it types only once the new window is in front, so the text can't end up in another app.

## Anti-cheat software

VALORANT's anti-cheat may see a program that moves the mouse as a cheat. Kittiwake doesn't listen or start Ocellus while VALORANT is open, and closes Ocellus when the game starts. Quitting Kittiwake before you play is safer still.

Other full-screen games get the shortcut back while they run.

## Screenshots and recordings

From your first word until the command is over, Windows leaves Kittiwake's own overlay out of screenshots and recordings, so that Ocellus sees the app underneath. Use `--filmable` to record a demo.
