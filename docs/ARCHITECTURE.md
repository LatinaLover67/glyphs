# Architecture

Electron and TypeScript. The code that sees, the code that acts, Claude Code and the speech model run in separate processes.

```mermaid
flowchart LR
  subgraph windows [Windows, sandboxed]
    panel[Panel]
    settings[Settings]
    overlay[Overlay, one per screen]
    capture[Capture, hidden]
    voice[Voice, hidden]
  end
  main[Main process<br/>agent engine]
  input[Input host<br/>mouse, keyboard, kill switch]
  ui[Accessibility reader]
  panel <--> main
  settings <--> main
  main --> overlay
  capture -->|still JPEGs| main
  voice -->|speech clips| main
  main <--> input
  main <--> ui
  main <-->|text and stills| claude[Claude Code, no tools]
  claude <-->|your Claude plan| anthropic[(Anthropic<br/>Claude)]
  main <-->|this computer only| hear[llama.cpp, processor<br/>Cohere Transcribe]
  main <-->|this computer only| speak[llama.cpp, processor<br/>Kokoro]
```

## The parts

| Part | Where | Job |
|---|---|---|
| Desktop interface | `src/renderer/` | Panel, settings, overlay. React for the first two, plain DOM for the overlay |
| Screen capture | `src/renderer/capture`, `src/services/capture` | Keeps a video stream of one screen open during a task, hands out stills, notices when the screen settles, blacks out private apps |
| Agent engine | `src/services/agent` | The loop: look, think, check the risk, act, look again. Knows nothing about Electron, so it is tested with fakes |
| Claude | `src/services/claude` | Fetching and signing in, finding the models of the plan, one background conversation per task, its short answers turned into our own tools, the limit of the plan |
| Speech models | `src/services/local` | Download with resume and fingerprint check, starting and stopping them, cutting long recordings where the speaker pauses, making the sound of the answers |
| Opening things | `src/services/apps` | Understands "open Google Docs in my browser" without a model: apps, websites, searches, settings pages, folders |
| Input control | `src/services/input` | Pacing and coordinates in the main process; the actual events in the input host |
| Voice | `src/renderer/voice`, `src/services/voice` | Microphone, the phrase in the tray, captions, spoken commands, spoken replies |
| Events and state | `src/main/store.ts`, `src/shared/ipc.ts` | One state object, pushed to the windows on every change |
| Security and permissions | `src/services/security`, `src/services/agent/risk.ts` | System permissions, action policy, optional history |

## One step of a task

Before the first step, `AgentEngine.take` looks for what needs no model: a lesson ("when I say…") is stored, and what the request names is opened, and what amounts to a key or a scroll (`agent/quick.ts`) is done. If nothing is left after that, the task ends there, without a picture of the screen being taken. Otherwise:

1. **Wait for quiet.** If the user's hand is on the mouse, wait until it rests.
2. **Look.** One JPEG of 1920x1080 around the window in use, and the names and positions of controls in it when the app provides them.
3. **Think.** The reply streams, and each move is made as soon as it is complete, while the rest is still being written. A new instruction cancels it.
4. **Check.** Each action goes through `risk.ts`, which looks at the real control under the pointer, the app in front and the text to be typed.
5. **Act.** Before a click, the spot is compared with the picture the model saw. If it changed, the click is dropped and the agent looks again.
6. **Settle.** Wait until the screen stops changing, a tenth of a second when it reacts at once, then repeat. When Claude has sent its last word along with the last actions and they went well, there is no further look.

## Decisions worth knowing

**The kill switch lives next to the trigger.** Input is sent by a separate process that also watches for the user's own mouse and keyboard. When it sees them, it locks itself before the next event goes out. No message to the main process is needed, so this works even if the rest of the app hangs. Our own events carry a marker, which is how the two are told apart.

**On Windows the two small processes are one program in Blood.** `native/` has it: `helper act` is the input host, `helper read` the accessibility reader. Both speak the same messages as the processes in Node.js, one line each, and need a tenth of their memory. [Blood](https://github.com/anomalyco/blood) is a very young language, so the others stay. `src/services/native/helper.ts` starts the Blood program and goes on with the other process if it is missing, does not start or ends. macOS and Linux have only the others. `native/build.ps1` builds it, `.github/workflows/blood.yml` compares both. `GLYPHS_HELPER=node` switches it off.

**On Windows the panel is a program of its own, in Rust.** `rust/panel/` draws it without a browser engine: every pixel itself, with the glass from the compositor of Windows behind it. It gets the state of the app in lines of JSON and answers with the names of the calls the page uses, which go through the same list of what a panel may ask for. `src/main/rust-panel.ts` talks to it, and starts it again when it hangs or ends. `src/main/panel.ts` puts the page in its place when the program is missing, does not start, keeps ending, cannot be kept out of recordings, or when a screen reader is on, because what is drawn says nothing to one. macOS and Linux have only the page. `node rust/build.mjs` builds it, `.github/workflows/rust.yml` draws every moment of it, uses it with a real mouse and keyboard, and runs the whole app with either panel. `GLYPHS_PANEL=page` switches it off.

**The agent cannot press its own buttons.** While an approval is on screen, input is locked. If the panel covers a target, it lets clicks through for that one action.

**The panel asks where the mouse is.** Its window is larger than what is drawn, so it takes clicks only where something is drawn and lets them through elsewhere. Up to 0.7.3 it relied on being told about mouse movements. Windows silently stops telling an app that was busy for too long, and then nothing on the panel could be clicked until Glyphs was restarted. Now `PanelWindow.aim` looks 40 times a second. A page that breaks down or hangs is loaded again; it loses nothing, because the main process holds the state.

**Files are read in the page.** `renderer/panel/read.ts` turns what was dropped, pasted or chosen into text or JPEGs, and `main/attachments.ts` checks the result and keeps it until the next request. The main process never opens a file or learns its path. The panel in Rust cannot do that, and should not: it hands over the unread bytes, and `renderer/reader`, a hidden page that is there for only as long as files come, reads them with the same code. Claude gets everything as it is.

**Controls by name first, pixels second.** Accessibility data (UI Automation on Windows, AXUIElement on macOS, AT-SPI on Linux) gives exact positions. Apps without it still work from the picture.

**The sure things do not need a model.** Opening is what people ask for most, and it needs no thinking. `apps/request.ts` reads such requests with plain rules, `apps/places.ts` knows the usual websites, new documents, searches, settings pages and folders, and `apps/launcher.ts` knows what is installed. It only acts when every word is accounted for: "open the last email from Dana" goes to the model as it is.

**A website is searched with its own search bar.** `apps/searchbar.ts` finds it among the controls of the window: a field that says it searches, near the top, and never the bar of the browser. `AgentEngine.seek` clicks it, makes sure that the keyboard is in it, types, reads back what it holds and presses Enter. It only says that it looked something up when the words then stand in the title or the address. When anything is not as it should be, Claude gets the picture, with the same rule. Remembered tasks from before 0.18.0 that went through the address are forgotten.

**What worked is done again without thinking.** `agent/routines.ts` writes down the steps of a task by the name, kind and state of each control, never by position. The next time the same request comes, `AgentEngine.replay` looks for each control in the list Windows gives, without a picture, and does the step through the same checks as any other. When a control is missing, there twice or in another state, Claude gets a picture and goes on from there. Glyphs says "Done" by itself only when the window then looks the way it did last time and that differs from before. Otherwise Claude looks once more.

**Invisible windows.** Some programs, such as NVIDIA's overlay, lay an invisible window over the whole screen, and Windows then names that one as the control under the mouse. `ui-tree/win32-uia.ts` compares it with the window a click would really reach, and looks inside that one instead.

**Teaching is reading, not training.** Claude itself never changes. What you teach is stored as short sentences. One that stands for the whole request replaces it, and up to eight that fit go along with the task (`agent/lessons.ts`).

**Claude thinks, and nobody sees it.** `claude/session.ts` keeps Claude Code open in the background during a task, so each question is on its way at once, and tells it only what is new: the latest picture and what became of its last actions. One is started while you are still typing. It gets no tools, no settings and no saved chats. Its answers are kept as short as possible (`["click",960,540]`), because every word it writes is time you wait, and `claude/talk.ts` turns them into our tools before anything happens. So approvals, the kill switch and the overlays do not depend on it. A new task gets a new conversation, which keeps the use of the plan low. So does a new choice of model or effort: a running task goes on with it from its next step, and the new conversation is told what happened so far.

**Few questions, because each one costs more than a second.** Measured: the wait before Claude's first word is about 1 second, whatever the size of the picture or the model, and five new pictures at once take only a little longer than one. So Claude is told to plan far ahead, and the engine helps it to:

- **Several looks in one answer.** `["look"]` between two moves takes a picture right there, and Claude gets all of them together at the end, in their order (`peek` in `agent/engine.ts`). At most eight, and only the last picture counts for positions.
- **Clicks by name.** `["click","Next"]` waits up to 4 seconds until exactly one control with that name is there, can be pressed, stands still and is not covered (`agent/called.ts`). It then takes the same path as any other click, with the same questions to the user.
- **A changed look is no reason to stop.** A button planned in advance may light up in the meantime. It is still pressed if name, kind, state, place and window are what Claude saw. Anything else is looked at again.
- **Waits end by themselves** as soon as something large has changed and is at rest (`capture/rest.ts`). A loading circle keeps them going a little longer.
- **The picture does not wait for the names of the controls.** They are read at the same time, and are there before the first click needs them.

**The models are found, not listed.** `claude/models.ts` greets Claude Code once a day, which answers with the models it knows for the account. No model is asked, so this counts towards no limit. Models that come out after this version appear by themselves. That list is not proof that a model is included: it names Fable on a Pro plan as well, where Claude Code would charge usage credits without asking a program like this one. So `included` in `claude/spec.ts` lets through only Haiku, Sonnet and Opus, and everything else only on Max, Ultra and Enterprise. It is applied where the program is started, not just in the menus, so a setting changed by hand cannot get around it.

**A list may hang over the panel's edge.** The page reports the open list of models as a second area that takes clicks (`panel/surface.ts`). Nothing blurs what is behind it there, so it is nearly solid.

**Without Claude nothing thinks.** Up to 0.9.0 a small model on this computer took over when Claude was out of reach. It was slow and often wrong, and is gone. When Claude's program breaks down, it is started once more. When Claude is signed out, out of reach or at its limit, the task ends and the panel says why. Opening things and teaching go on, because they need no model. At the start it takes a moment to find out who is signed in; until then the state is `checking`, and a request waits for it instead of sending the user to connect.

**Loading hides behind typing and talking.** Claude is started when the panel's text field is clicked, when the key to talk is pressed, or when Glyphs is called. The speech model loads when Glyphs begins to wait in the tray, so that the first call is not kept waiting, and again as soon as somebody begins to speak. After two minutes without a sound it leaves the memory, because it takes more of it than all the rest of Glyphs. It is back in less than half a second, long before a sentence is over. It runs on the processor and leaves the graphics card alone.

**A few mistakes are caught in the engine.** They came up with the small model, and any model can make them. A second click in the same reply is made only if its spot still looks as it did in the picture; otherwise it looks again. It is told what a picture seldom shows, such as a saved file or a closed window. The same words are not typed twice in a row without a second look, and a whole text is not replaced where something was only to be added.

**No model may go in circles.** After the same step three times, it is told to try something else. After six, you are asked whether to go on.

**Two coordinate systems.** Everything above the input controller uses Electron's scaled units. `src/main/desktop.ts` converts to real pixels at the edge, so mixed-DPI screens stay correct.

**The glass is Windows' own.** A web page cannot blur what is behind its window. `src/main/glass.ts` asks the Windows compositor for a blurred backdrop inside the panel's window and gives it the panel's shape. The page (`renderer/panel/surface.ts`) reports that shape on every frame in which it changes. The blur is about 30 ms behind while the panel grows, because the page takes that long to reach the screen and bare glass looks worse than a late one. Settings uses the acrylic that Windows offers to ordinary windows. The overlay lies over other apps and cannot blur them, so its labels are dark and nearly solid.

**The answer is spoken while it is still being made.** The natural voice takes about half as long to make a sentence as to say it. So `voice/aloud.ts` cuts the text where a speaker breathes: a short part first, because it is waited for, then longer ones, each made while the one before is heard. The voice window puts them together without a gap. It uses the whole processor for these moments; the graphics card would need seconds for every new length. If anything goes wrong before the first word, the voice of the system says it all.

**Holding a key to talk.** `main/talk-key.ts` asks Windows about that one key every 15 ms. It does not listen to the keyboard, so what the user types never passes through it. A key that joins within 0.4 s makes it a shortcut, and the recording is dropped; later on people may type or play while they talk. The voice window has everything ready except the microphone, which then opens in 25 to 60 ms. Pressing this key during a task is not a takeover.

**Nothing decides what counts as speech while the key is down.** Up to 0.8.1 a detector, a limit on loudness and a limit on pauses stood between the microphone and the speech model, and each of them lost words. Now everything between pressing the key and letting go is recorded, plus a quarter of a second for the last word, and goes to the model as one piece. Noise alone gives no words. The browser takes out background noise and evens out the loudness.

**Writing down begins before the key is let go.** When the speaker pauses for a quarter of a second within the first twelve, everything said until then goes to the speech model. If nothing at all stirs until the key is let go, that text is used, and the wait for a last word is left out. If anything stirred, however quiet, all of it is written down anew. So this only saves time, and decides nothing.

**A microphone can be dead without anybody saying so.** A wireless headset that is switched off stays the chosen device and gives perfect silence, and after the computer has slept an open microphone may give nothing more. `renderer/voice/line.ts` watches for both. After four seconds of perfect silence, or a quarter of a second while the key is held, another microphone listens as well, and whichever hears something counts. If no sound arrives at all, or the list of microphones changes, or Windows wakes up or is unlocked, the microphone is opened anew.

**Listening for its name happens only in the tray.** While the panel is hidden, the voice window keeps the microphone open and `renderer/voice/ear.ts` cuts out what stands out from the quiet. Only the first 2.2 s of each piece are written down, and `wakes` in `voice/intents.ts` looks whether they begin with "Hey Glyphs". If not, they are forgotten: not shown, not stored, not sent. The rest of a piece is written down only after a call. Who says the phrase and then takes a breath may go on within 5 s after the panel has come; that is timed by the sound itself, so a slow computer does not cut anybody off. Up to 0.14.2 it was 1.8 s from the end of the phrase, and most of that was over before the panel was to be seen. A new noise that never lets up, such as a fan, counts as silence after 1.6 s. Losing a word matters little here, because the phrase can be said again, and requests are best given with the key. The key takes the microphone over at any time and gives it back.

**The same steps, with other names.** `agent/pattern.ts` compares a new request with those that worked. A word may change only if it turns up in exactly one step, as the name of what was clicked or the text that was typed; all others have to be the same, and there must be one way only to lay the new words over the old. Names that ask for more ("something funny", "ideas in the documents folder") go to Claude. Whether it worked is checked without the names: the window has to look the way it did, and the new name has to stand where the old one stood.

**What Windows can be told is not clicked.** `main/system.ts` sets the volume through Core Audio, light and dark through the registry and a message to all windows, and makes folders itself. Each of these returns its opposite, which is what *Undo* does later. `agent/quick.ts` decides, by the whole sentence, whether a request is one of them.

**Undo is a list.** While a task runs, `agent/undo.ts` notes each step with what the control held and whether it was on. If every step has an exact opposite, they are done in reverse. If not, Claude gets the list as a new task. Ctrl+Z is refused in File Explorer then, because its undo is one list for all windows and would reach what the user did there, too. A folder made in a window is looked up by its place and age, and only taken away while it is empty.

**Times are read without a model.** `services/timers/when.ts` reads the time, `timers.ts` decides whether a sentence is about one. A time counts only at the beginning or the end, and "send Sam a message that I come at 5" is left alone. `main/timers.ts` keeps them on the disk, writes down that one has come before it acts, so that none comes twice, and looks at the clock every 30 seconds, because a computer that sleeps does not count.

**The slow parts are done beforehand.** The input process, the control reader and the capture window start when you begin to type or speak, together with Claude. So does the picture of the screen, because opening it takes 0.5 to 0.8 s; it stays in the capture window and is closed again if no task follows. With 8 GB of memory or more, one Claude is kept ready all the time and replaced every three hours, and the speech model gets a moment of silence to write down every ten minutes, so that Windows does not move it to the disk. The list of screens is fetched a few seconds after the start, because asking Windows for it holds up the whole app for 0.4 s.

**The installer is a program of its own.** `scripts/setup` is C# for the .NET Framework that every Windows 10 and 11 has, so it opens at once and nothing is unpacked first. Its window is made of two: one holds the same compositor glass as the panel, the other, on top, the content, with the app's colours, letters and icon. `Job.cs` unpacks beside the old version and swaps the folders only when every piece matched its fingerprint; if that fails, the old one goes back. It notes what it installed and removes only that. The uninstaller is the same program without the app inside. `Motion.cs` has the movements of the panel once more, with the same times and curves.

**Repairing compares every file.** The list inside the installer has a fingerprint for each file. *Repair* compares them, a few at a time, and puts everything in place anew if one differs, with the same swap as an update. If none does, only the shortcuts and the entry in Windows are written again. It also works when `Glyphs.exe` or the note of what was installed is gone, because Windows still knows the folder.

**Updates are the installer once more.** `services/update/updater.ts` reads `latest.json` from the newest release on GitHub, fetches the installer with the same resumable, fingerprint-checking download as Claude Code and the voice, waits until nothing is going on, and starts it with `--quiet --again=hidden`, or `shown` when the panel was open. It asks every ten minutes, and when the panel comes or the computer wakes up, but not twice within a minute: the file it asks for has 127 bytes. After a download that failed it rests for half an hour. The button on the panel does not wait for a quiet moment, only for a running task. The installer closes Glyphs, swaps the folders and starts Glyphs again, also when it failed, so nobody is left without one. A note on disk tells the next start whether it worked. A version that failed once is not tried again by itself, only with the button. The place on GitHub is built in from `package.json`; nothing that is downloaded can point somewhere else. Only a copy that was installed does any of this. The same goes for *Uninstall* in Settings: `main/remove.ts` only opens the uninstaller that lies beside the app, which asks once more and then closes Glyphs.

**Setting up is done by the app, and shown by the installer.** The installer starts the new app hidden, with the name of a pipe that only this Windows user can open, and that lasts as long as the installer does. Over it go short lines of text: the app tells how far Claude and the voice are (`src/main/setup.ts`), the installer passes on the colour, the key, *connect*, *cancel*, *voice* and *open* (`Line.cs`), and nothing else is accepted. So there is one place that downloads, checks fingerprints and signs in, and no login or token ever passes through the installer. While it is open, the app stays off the screen and does not listen. When it closes, the app goes on with whatever is still downloading.

**One place for motion.** `renderer/motion.tsx` and `motion.css` hold every animation. Each one says something: a rim of light means working, a shimmer means thinking, a wave means the microphone is open, digits roll when the step changes, a tick lands when a task ends, a field shakes when something is missing in it. Things arrive softly and leave about twice as fast. `panel/slide.ts` keeps the conversation attached to the panel's edge while it grows and shrinks, so nothing you are reading jumps. `renderer/still.ts` decides whether anything moves at all.

**Pages come from the app itself.** Windows load from a private `app://` address with a strict content policy, no Node access, and a list of which window may call what.

**Three systems, one engine.** Everything that touches the system sits behind a few small interfaces: `input/drivers` (mouse, keyboard, windows, takeover), `ui-tree` (controls), `capture`, `apps/launcher.ts` and `main/unix-system.ts`. Each has one file per system, called through koffi, so there is nothing to compile. What decides, asks and stops is the same code everywhere.

**Linux with X11.** Mouse and keys go out through XTEST and what the user does comes in as raw XInput2 events, which tell a real mouse from the made-up one. The picture is put together from the windows themselves (`capture/eyes`), without those of Glyphs, because X11 has no way to hide a window from a screenshot. Controls come from AT-SPI over D-Bus, asked for level by level with all questions of a level at once.  Without a compositor nothing can be see-through, so the panel is cut to its shape and the drawings are left out.

**Linux with Wayland.** There is no one way there, so `input/drivers/wayland.ts` puts it together from what the desktop has. `native/wayland.ts` speaks the protocol itself, `native/portal.ts` the portals over D-Bus, `native/pipewire.ts` takes the picture, and nothing has to be compiled or installed. *Hands:* a virtual mouse and keyboard on Sway, Hyprland and their relatives, the portal RemoteDesktop on GNOME and KDE. There it types by your own keyboard layout (`wayland/layout.ts`), and pastes words that have letters it lacks. *Eyes:* screencopy, or a PipeWire stream whose open file is handed from the input process to the one that looks. *Windows:* each desktop is asked in its own words (`wayland/shells.ts`); where none knows, AT-SPI and the list of windows give names without exact places. KDE up to 6.8 takes a notch of the wheel for one pixel, so it gets fifteen. The question of the desktop is told which of our windows it belongs to, or it would come up behind it. *Takeover:* Wayland tells nobody about the user's keys, only that the computer is in use. `wayland/ears.ts` compares that with what Glyphs did itself, and while it types for long it stops for a moment now and then to listen. These pauses differ in length, because somebody who presses a key again and again could otherwise be in step with them and never be heard.

The panel stays an X11 window through XWayland, because no Wayland window may choose its place or stay on top. X11 does not know there where the mouse is, so the panel says beforehand where it takes clicks. Before Xwayland 24.1, windows there swallow every click on Sway and its relatives, so nothing is drawn on the screen and the panel makes way for the moment of a click. Hyprland is told not to blur or frame our windows. Sway puts windows where it likes and is told the place in its own words. The picture on Wayland has the panel in it, which is painted over before the model sees it.

**Updating without an installer.** `services/update/unix.ts` finds out how Glyphs got there. A Mac app, an AppImage and an unpacked folder are put beside the old one, checked, and swapped by a small script once Glyphs has closed; if that fails, the old one goes back. A package goes through `pkexec` and `dpkg`, `rpm` or `pacman`, so the system asks for the password and Glyphs never sees it. A Mac app without an Apple certificate is a stranger to macOS after each update. The script then gives back the app's own permissions, because the switches would stay on without doing anything, and macOS asks anew. That is why these two only update when the button is pressed.

**One file to download for each system.** `Glyphs.exe` is the installer for Windows. `Glyphs-mac.dmg` holds one app for both kinds of chips, put together by `scripts/universal.mjs`; its first update brings only the half that this Mac needs. `Glyphs-linux.run` is a script of thirty lines with the installer (`rust/install/`) behind it, once for each kind of chip. The installer reads `/etc/os-release`, takes the package for that family of systems from `latest.json`, checks its fingerprint and lets the system install it. As root, the file is copied to where nobody else can change it and checked once more. Systems that cannot be changed, and those without a package, get the folder. The website offers only the file for the visitor's own system.

**The test runs on computers at GitHub.** `.github/workflows/test.yml` starts the end-to-end test on macOS 15 and 26 and Ubuntu 22.04 and 24.04, installs what people download, and lets it check itself. `wayland.yml` does it in containers with GNOME, KDE, Sway, Hyprland and labwc, where `test/ci/person.ts` plays the user, and `packages.yml` runs the one installer on the distributions it is for, and opens the app for both kinds of Macs on both. `rust.yml` presses the buttons of the installer for Linux. They write what they found, with small pictures, into the notes of the run.

## Adding to it

- A tool: define it in `agent/tools.ts`, handle it in `AgentEngine.execute`, and give it a rule in `risk.ts` if it can have consequences.
- A website, settings page or folder: add a line in `apps/places.ts`.
- Another speech model: its files in `local/spec.ts`, and the ones until then as `before`. Whoever has those goes on speaking with them until the new ones are here, and then they are deleted.
- A platform: implement `InputDriver` in `services/input/drivers` and a reader in `services/ui-tree`.
