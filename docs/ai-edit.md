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

## Video types and the upload kit

Pick **Kind of Video** at the top of AI Auto Edit… (`videoType` in `ai.autoEdit`; `ai.videoTypes` lists them) to cut the footage the way that kind of video is usually made and posted. A type sets the style mix, the frame, the length, how long the opening hook is, and adds instructions for the planner; anything you set yourself (style, frame, captions) still wins.

| Type | Frame | Typical length | How it is cut |
| --- | --- | --- | --- |
| `short` | 9:16 | 45 s (Shorts can be up to 3 min) | hook in the first 2 s, one idea, loop-friendly ending |
| `vlog` | 16:9 | 10 min | teaser of the best moment, then the day in order |
| `travel_vlog` | 16:9 | 12 min | opening montage on music, then place by place |
| `tutorial` | 16:9 | 8 min | finished result first, then step by step, instructions never cut |
| `review` | 16:9 | 9 min | verdict teased, close-ups, good and bad, verdict |
| `unboxing` | 16:9 | 6 min | reveal flashed first, box to close-ups |
| `reaction` | 16:9 | 10 min | biggest reaction first, dead air cut |
| `podcast` | 16:9 | full episode | 30–60 s cold open, then the conversation in order |
| `podcast_clips` | 9:16 | 60 s | the single most quotable exchange |
| `gaming` | 16:9 | 10 min | best play first, replays in slow motion, hype stickers |
| `listicle` | 16:9 | 10 min | number one teased, items one by one, best last |
| `challenge` | 16:9 | 14 min | stakes up front, rising tension, outcome at the end |
| `documentary` | 16:9 | 20 min | a question up front, acts, narration kept whole |
| `music_video` | 16:9 | the song | the footage's own song plays whole, pictures change on its beats, strong look, no captions |
| `live_highlights` | 16:9 | 10 min | the best stream moments, setup and payoff kept together |
| `with_me` | 16:9 | 30 min | calm, long shots, soft music, no stickers |
| `behind_the_scenes` | 16:9 | 8 min | the finished thing first, then the making |
| `event_film` | 16:9 | 10 min | trailer-like opening, vows and speeches kept whole |
| `film_scene` | 16:9 | 5 min | establishing shots, then the dialogue back and forth in speaking order, plain cuts |
| `ride_vlog` | 16:9 | 15 min | best stretch of road first, then the route |

Every type but `music_video` keeps spoken sentences whole, also where the camera angle changes in the middle of one, and leaves out the silences of someone talking to the camera; footage nobody speaks in is spread between the spoken parts instead of waiting at the end. `vlog`, `unboxing`, `reaction`, `podcast`, `gaming`, `event_film` and `ride_vlog` open cold: their strongest moments play once at the start and again in their place. `music_video` takes the song from the longest clip that has music and nobody talking, plays it whole and without a cut, and changes pictures from all the clips on its beats (found in the sound); without a steady beat the pictures change at an even pace. `gaming` and `live_highlights` tell the run in order, replay loud moments in slow motion and never fast-forward. A tutorial opens on the line that mentions the finished result, an unboxing on the reveal, a review on the verdict tease, a challenge on its stakes. `short` and `podcast_clips` keep to one continuous stretch of talk rather than the best lines from all over the footage, opened by its punchiest line.

Footage that covers one dialogue scene in several takes (a close-up of each person saying their lines, as a scene is usually shot) is cut back and forth in speaking order, whatever the type: the establishing shots first (footage nobody speaks in, imported before the first take with lines), then one line from each person in turn, each followed by the silent rest of its take (a reaction, a held beat), takes with several people or nobody between the lines as cutaways after the first exchange, and footage imported after the last take with lines at the end. Inside the dialogue the cuts are plain and the performances keep their speed and framing. Any type finds such a scene by itself when the transcripts name two or more speakers, each talking in takes of their own, with short lines in short takes; `film_scene` always cuts this way, and without speaker names it counts each take with lines as one person. A `short` keeps the best run of the exchange.

With a type, the edit also gets **chapter markers** on the sequence (not for `short` and `podcast_clips`, where the site shows none), and an **upload kit** is saved (switch it off with **Save an upload kit**, `uploadKit: false`; ask for one without a type with `uploadKit: true`):

| File | What it holds |
| --- | --- |
| `titles.txt` | 3 to 5 title ideas, each at most 100 characters |
| `description.txt` | opening lines on what the video is about, the chapter list, a music credit for FilmCraft's own music, up to 3 hashtags; at most 5000 characters |
| `tags.txt` | search tags, under 500 characters in all |
| `chapters.txt` | `00:00 Intro`… — at least three, the first at 0:00, each 10 s or longer, so the site shows them |
| `thumbnail-1.jpg`… | the best frames for a thumbnail (well exposed, colourful, people, not blurred), spread over the video, in the sequence's frame size |
| `captions.srt` | the edit's captions, when it has them |
| `upload-guide.md` | the export preset and bitrate, every item above, the end screen window (the last 20 s of a video of 25 s or more) and checks: a vertical video over 3 minutes posts as a regular video, only vertical or square videos count as Shorts, and a Short over one minute with any copyright claim is blocked (music from your own folder could be claimed; FilmCraft's generated music is original) |
| `kit.json` | all of it for scripts |

Title, description, tags and a few words for the thumbnail are written by the AI model you chose for the edit, when it has a key (Gemini, Claude, ChatGPT, Ollama, an OpenAI compatible server or Apple's on-device model). The model gets the same summary as the planner (labels, clip names, what is said) and never the video. Without a model, or when it fails, FilmCraft's own templates for the type write them and the guide says why. Chapter times are always FilmCraft's own, so they match the edit.

The kit goes to `Upload Kits/<sequence>` beside the saved project, else to `Upload Kits` in FilmCraft's data folder, or to `kitFolder`. Sequence ▸ AI Auto Edit ▸ Save Upload Kit (`ai.uploadKit`) writes it again for the last AI edit, with new thumbnails and captions from the sequence as it is now; `videoType` or `title` there redrafts the text for another type. Chapters and timings come from the AI edit as it was built, so redo the kit after big changes to the cut.

FilmCraft never uploads anything: you post the video and paste the kit yourself.

Sources for the posting rules: YouTube Help pages on recommended upload encoding settings, video chapters, custom thumbnails, three-minute Shorts, end screens, editing video settings (title and description limits) and supported subtitle files.

## Generate Vertical Videos

Sequence ▸ AI Auto Edit ▸ Generate Vertical Videos… (`ai.generateReels`) turns one batch of videos and photos into several short 9:16 videos of different kinds, each in its own sequence, all in one undo step. Add the files in the dialog (or select them in the Project panel), pick how many videos, their length and which kinds take turns:

| Kind | What it does |
|---|---|
| Best Moments | The strongest moments, the best one first as the hook, the others in the order they happened, a cut every two beats, the best moment again in slow motion at the end. |
| Beat Montage | Videos and photos cut on every beat of upbeat music: four quick cuts as the hook, then every two beats, photos pushed in, a whip on the bar now and then. |
| Photo Story | The photos as a slideshow that moves: each one slowly pushed in or panned across toward its subject, soft dissolves, calm music, a warm look. Needs photos. |
| Mini Vlog | Whole sentences in the order they were said, the most catching line first, captions all the way, photos and quiet shots between lines, music low under the speech. Needs speech (a transcript; clips are transcribed first when speech-to-text is available). |
| Quick Cuts | Short and fast on driving music: eight cuts on the beat as the hook, punch-ins, moving shots sped up. |
| Cinematic | The most beautiful steady shots in order, a cut every bar, slow motion (optical flow) and slow camera pushes, dissolves, a teal and orange grade, epic music. |

How it edits: the music is FilmCraft's own, generated per video, so its tempo is known and every cut of a music-led video lands on a beat; it starts on the full beat and fades at the end. Shots are looked at again ten times a second so no piece crosses a cut; empty pictures (a bare wall, a table with nothing on it), talk to camera in silent montages and shots that look alike are avoided; a video spreads over the clips, and later videos of a batch pick other moments and open on other shots. The 9:16 crop is placed on the subject of each shot and photo (texture, colour, skin tones and movement); photos always move. Captions are big, bold and outlined, above where the apps put their buttons, and go into the picture when a video is saved as an MP4 (`export`). With too little material a video gets shorter instead of repeating itself.

Limits: it does not recognise faces or objects (the subject is found from how the picture looks), it can't tell a title card in the footage from a shot, it uses FilmCraft's own music only (not the music folder) and it makes no upload kit.

## Apple on-device model

The helper in `tools/apple-ai-helper` is a small Swift command line program, because Apple's Foundation Models and Vision frameworks have no Rust bindings. It is optional and separate from the Rust app (a departure from the Rust-only rule, kept outside the workspace). Build it on the Mac as its README says and put `filmcraft-apple-ai` on your `PATH`, in `~/.local/bin`, or beside the FilmCraft executable. AI Providers… shows whether it was found and whether Apple Intelligence is ready.

## Automation

```
ai.autoEdit {"style":"reels:60,travel:40","provider":"gemini","aspect":"9:16","title":"Goa trip","notes":"keep the sunset shots","wait":true}
ai.autoEdit {"videoType":"travel_vlog","provider":"claude","title":"Goa trip","wait":true}
ai.videoTypes {}
ai.uploadKit {"videoType":"short","folder":"~/Desktop/Goa kit"}
ai.providers {"check":true}
ai.generateMusic {"mood":"chill","seconds":45}
ai.reelStyles {}
ai.generateReels {"paths":["~/Trip/a.mp4","~/Trip/b.jpg"],"count":5,"styles":["highlights","beat_montage","photo_story"],"seconds":20,"title":"Goa trip","export":true,"wait":true}
```

Without `wait`, `ai.autoEdit` returns a job and the edit is built when it finishes.
