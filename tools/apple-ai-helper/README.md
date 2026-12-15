# filmcraft-apple-ai

The Apple Intelligence helper for FilmCraft's **AI Auto Edit**. FilmCraft starts it as a child
process when you pick *Apple Intelligence (on device)*:

- **Planning:** Apple's on-device foundation model (the FoundationModels framework) reads the
  footage summary and the editing style and writes the edit plan.
- **Seeing:** Apple Vision's image classifier labels a still of each strong shot ("beach",
  "motorcycle", "wedding dress"…). FilmCraft uses the labels with every provider, including the
  built-in planner and *auto* style, whenever this helper is installed.

Nothing leaves the Mac.

## Requirements

- macOS 26 or later on Apple silicon, with Apple Intelligence turned on
  (System Settings ▸ Apple Intelligence & Siri). Vision labels work on older macOS too.
- Xcode 26 or later (or its command line tools) to build it.

## Build and install

```sh
cd tools/apple-ai-helper
swift build -c release
mkdir -p ~/.local/bin
cp .build/release/filmcraft-apple-ai ~/.local/bin/
~/.local/bin/filmcraft-apple-ai status   # {"available":true} when ready
```

FilmCraft looks for it next to its own executable, at `$FILMCRAFT_APPLE_AI_HELPER`, in
`~/.local/bin`, `~/.cargo/bin`, `/usr/local/bin`, `/opt/homebrew/bin` and on `PATH`.

## Protocol

JSON on stdin and stdout:

| Command | Input | Output |
|---|---|---|
| `status` | none | `{"available": bool, "reason": str?}` |
| `generate` | `{"system": str, "prompt": str}` | `{"text": str}` or `{"error": str}` |
| `classify` | `{"images": [path]}` | `{"labels": [[str]]}` |

The on-device model has a small context window, so FilmCraft sends it a compact prompt (at most 30
shots). When it fails or answers with something unusable, FilmCraft uses its built-in plan and
says so.
