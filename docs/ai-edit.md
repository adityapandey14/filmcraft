# AI Auto Edit

AI Auto Edit (Sequence ▸ AI Auto Edit…, command `ai.autoEdit`) turns raw clips into a finished first cut in a new sequence: it picks the best shots, orders them, sets the pace, reframes for the chosen frame, adds transitions, a colour look, captions, a title, background music where it fits and meme style stickers where they fit. Everything it places is an ordinary clip, effect or graphic, so you can change any of it, and one Undo removes the whole edit.

## How it works

1. **Analysis (on your computer).** FilmCraft samples each clip's frames and measures motion, brightness, colourfulness and scene cuts, splits long shots, reads the audio loudness and, when a transcript exists or speech to text is available, what is said in each shot. On a Mac with the Apple helper (below), Apple's Vision framework also labels what is in the frames (beach, road, people, food and so on).
2. **Planning.** A planner turns that summary into an edit plan: which pieces to use and in what order, speed changes, punch-ins, transitions, the look, titles, music cues (from, to, mood, why) and sticker cues (when, which, why). The plan is checked and repaired before anything is placed (pieces inside their clips, cues inside the edit, known moods and stickers only). If a provider fails, the built-in planner takes over and the result says why.
3. **Building.** The plan becomes a new sequence, as one undo step.

## Planners

| Provider | Where it runs | Key |
| --- | --- | --- |
| Built-in | on your computer, no model | none |
| Apple Intelligence | on your Mac (macOS 26 or later, Apple Intelligence on), through the `filmcraft-apple-ai` helper | none |
| Ollama | your Ollama server (default `http://127.0.0.1:11434`) | none |
| Gemini | Google | `GEMINI_API_KEY` or AI Providers… |
| Claude | Anthropic | `ANTHROPIC_API_KEY` or AI Providers… |
| ChatGPT (OpenAI) | OpenAI | `OPENAI_API_KEY` or AI Providers… |
| OpenAI compatible | any server with an OpenAI style chat API (LM Studio, OpenRouter, Groq and others) | `OPENAI_COMPATIBLE_API_KEY` or AI Providers… |

Sequence ▸ AI Auto Edit ▸ AI Providers… (`ai.setProvider`) stores a key, a model and a server address per provider. Keys are kept in `ai-providers.json` in FilmCraft's data folder, readable only by you, and never in a project or a log; no command returns them. An environment variable wins over a stored key. `FILMCRAFT_<PROVIDER>_BASE_URL` overrides a server address. Only the analysis summary (numbers, labels and transcript text) is sent to a cloud provider, never the video itself.

## Styles

`reels`, `shorts`, `podcast`, `podcast_clip`, `vlog`, `travel`, `riding`, `wedding`, `cinematic`, `music_video`, `sports`, `documentary`, or `auto`, which picks a mix from the footage. Mix styles with weights, for example `reels:60,travel:40`: pacing, transitions, look, captions, music and stickers blend in proportion. `ai.styles` lists them.

## Background music and stickers

The planner decides where music helps (montages, travel, riding, quiet stretches) and where it would get in the way (people talking, which instead gets music ducked under the voice or none). It picks a mood per cue. Music comes from your own music folder when you set one (AI Music and Sticker Folders…, `ai.setLibrary`) and the planner finds a matching file name; otherwise FilmCraft composes an original track for the mood in code (`ai.generateMusic`). Those generated tracks are FilmCraft's own work and free to use anywhere, including monetised posts; they are saved in `AI Music` in the data folder.

Stickers are placed on funny, surprising or hype moments (for example a joke in the transcript, a sudden cut in motion). They are FilmCraft text stickers (LOL, WOW!, OMG, WAIT FOR IT..., EPIC and others), drawn as graphics with our own styling, or images from your own sticker folder. FilmCraft downloads no music or images from the internet, so nothing it adds needs a licence beyond what you supplied yourself.

`ai.lastResult` and the toast after each edit list every music cue and sticker with its source and the planner's reason.

## Apple on-device model

The helper in `tools/apple-ai-helper` is a small Swift command line program, because Apple's Foundation Models and Vision frameworks have no Rust bindings. It is optional and separate from the Rust app (a departure from the Rust-only rule, kept outside the workspace). Build it on the Mac as its README says and put `filmcraft-apple-ai` on your `PATH`, in `~/.local/bin`, or beside the FilmCraft executable. AI Providers… shows whether it was found and whether Apple Intelligence is ready.

## Automation

```
ai.autoEdit {"style":"reels:60,travel:40","provider":"gemini","aspect":"9:16","title":"Goa trip","notes":"keep the sunset shots","wait":true}
ai.providers {"check":true}
ai.generateMusic {"mood":"chill","seconds":45}
```

Without `wait`, `ai.autoEdit` returns a job and the edit is built when it finishes.
