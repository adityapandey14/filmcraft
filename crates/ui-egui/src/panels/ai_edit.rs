//! Sequence ▸ AI Auto Edit: the AI Auto Edit… dialog (the kind of video to post, styles and their
//! mix, planner, title and instructions, music, stickers and the upload kit), the Generate Vertical
//! Videos… dialog (the videos and photos to use, how many vertical videos and of which kinds), the
//! Match a Reference Video… dialog (the reference file or link, the videos to edit, length and
//! sound) and the AI Providers… dialog (API keys, models, server addresses, music and sticker
//! folders). They only gather values: the engine commands `ai.autoEdit`, `ai.generateReels`,
//! `ai.matchReference`, `ai.setProvider` and `ai.setLibrary` do the work, so the CLI and agents can
//! do everything the dialogs do.
//!
//! Automation keys: `aiAutoEdit.*`, `aiReels.*`, `aiMatch.*` and `aiProviders.*`, with `.ok` and
//! `.cancel`.

use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, HostedParamDialog, Param, ParamDialog, ParamKind, ParamResult};
use craft::ui::runtime::env::Label;
use craft::ui::value_drag::SliderScale;
use serde_json::{Value, json};

use super::command_forms::{self, Accepted, FormOwner};
use crate::FilmcraftApp;

/// Style slots in the dialog.
const SLOTS: usize = 3;

struct AutoEditOwner;

impl FormOwner for AutoEditOwner {
    fn accept(&mut self, app: &mut FilmcraftApp, ctx: &egui::Context, result: &ParamResult) -> Accepted {
        let f = &result.fields;
        let mut mix = Vec::new();
        for k in 1..=SLOTS {
            let style = f.text(&format!("style{k}")).unwrap_or("none");
            let weight = f.number(&format!("weight{k}")).unwrap_or(0.0);
            if style != "none" && weight > 0.0 {
                mix.push(format!("{style}:{weight:.0}"));
            }
        }
        let video_type = f.text("videoType").filter(|t| *t != "none").map(str::to_string);
        // with a video type, an untouched style (Auto alone) leaves the type's own mix in charge
        let style_untouched = mix.is_empty() || mix == ["auto:100"];
        if mix.is_empty() {
            mix.push("auto".into());
        }
        let text = |k: &str| f.text(k).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
        let mut p = json!({
            "style": mix.join(","),
            "provider": f.text("provider").unwrap_or("builtin"),
            "music": f.bool("music").unwrap_or(true),
            "stickers": f.bool("stickers").unwrap_or(true),
            "variation": f.number("variation").unwrap_or(0.0).max(0.0) as u64,
        });
        if let Some(m) = text("model") {
            p["model"] = json!(m);
        }
        if let Some(t) = text("title") {
            p["title"] = json!(t);
        }
        if let Some(n) = text("notes") {
            p["notes"] = json!(n);
        }
        if let Some(a) = f.text("aspect").filter(|a| *a != "style") {
            p["aspect"] = json!(a);
        }
        if let Some(t) = video_type {
            p["videoType"] = json!(t);
            p["uploadKit"] = json!(f.bool("uploadKit").unwrap_or(true));
            if style_untouched && let Some(m) = p.as_object_mut() {
                m.remove("style");
            }
        }
        match app.session.execute("ai.autoEdit", p) {
            Ok(_) => {
                result.remember(ctx);
                app.ui.status = tl!("AI Auto Edit started: the new sequence opens when it is ready (Jobs shows the progress)").to_string();
                Accepted::Close
            }
            Err(e) => Accepted::Refused(e.to_string()),
        }
    }
}

fn style_options(styles: &[(String, String)], with_none: bool) -> Vec<(String, Label)> {
    let mut out: Vec<(String, Label)> = Vec::new();
    if with_none {
        out.push(("none".into(), tl!("None").into()));
    }
    out.push(("auto".into(), tl!("Auto (from what the footage shows and says)").into()));
    for (id, name) in styles {
        out.push((id.clone(), name.clone().into()));
    }
    out
}

/// Open AI Auto Edit….
pub fn open_auto_edit(app: &mut FilmcraftApp, ctx: &egui::Context) -> Result<Value, String> {
    let info = app.session.execute("ai.providers", json!({})).map_err(|e| e.to_string())?;
    let styles: Vec<(String, String)> = app.session.execute("ai.styles", json!({})).map_err(|e| e.to_string())?["styles"]
        .as_array()
        .map(|a| a.iter().map(|s| (s["id"].as_str().unwrap_or_default().to_string(), s["name"].as_str().unwrap_or_default().to_string())).collect())
        .unwrap_or_default();
    let types: Vec<(String, String)> = app.session.execute("ai.videoTypes", json!({})).map_err(|e| e.to_string())?["videoTypes"]
        .as_array()
        .map(|a| a.iter().map(|t| (t["id"].as_str().unwrap_or_default().to_string(), t["name"].as_str().unwrap_or_default().to_string())).collect())
        .unwrap_or_default();
    let default = info["default"].as_str().unwrap_or("builtin").to_string();
    let providers: Vec<(String, String)> = info["providers"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|p| {
                    let id = p["id"].as_str().unwrap_or_default().to_string();
                    let mut name = p["name"].as_str().unwrap_or_default().to_string();
                    if p["needsKey"].as_bool() == Some(true) && p["keySet"].as_bool() != Some(true) {
                        name = format!("{name} ({})", tl!("add an API key in AI Providers…"));
                    }
                    (id, name)
                })
                .collect()
        })
        .unwrap_or_default();
    let form = HostedParamDialog::new(ctx, "aiAutoEdit", DialogFields::new(), move |_| {
        let mut type_options: Vec<(String, Label)> = vec![("none".into(), tl!("None (use the styles below)").into())];
        type_options.extend(types.iter().map(|(id, name)| (id.clone(), name.clone().into())));
        let mut rows = vec![
            Param::section(tl!("Video Type")),
            Param::new("videoType", tl!("Kind of Video"), ParamKind::choice(type_options, Some("none".into())))
                .searchable()
                .tooltip(tl!("The kind of video you are posting, such as a Short, a vlog, a tutorial or a podcast episode: it sets the styles, frame and length the way such videos are usually cut")),
            Param::new("uploadKit", tl!("Save an upload kit"), ParamKind::bool(true)).tooltip(tl!(
                "Title ideas, a description with chapters, tags, thumbnail frames, a caption file and an upload guide, written with the AI model below when it has a key"
            )),
            Param::section(tl!("Style")),
        ];
        for k in 1..=SLOTS {
            let (default_style, default_weight) = if k == 1 { ("auto", 100.0) } else { ("none", 50.0) };
            rows.push(
                Param::new(format!("style{k}"), tlf!("Style {n}", n = k), ParamKind::choice(style_options(&styles, k > 1), Some(default_style.into())))
                    .searchable(),
            );
            rows.push(
                Param::new(format!("weight{k}"), tl!("Share"), ParamKind::range(0.0, 100.0, default_weight, SliderScale::Linear))
                    .step(5.0)
                    .short_slider()
                    .tooltip(tl!("How much of this style goes into the mix")),
            );
        }
        rows.push(Param::new(
            "aspect",
            tl!("Frame"),
            ParamKind::choice(
                vec![
                    ("style".into(), tl!("As the video type or style says").into()),
                    ("9:16".into(), tl!("9:16 vertical (Reels, Shorts, TikTok)").into()),
                    ("16:9".into(), tl!("16:9 wide").into()),
                    ("1:1".into(), tl!("1:1 square").into()),
                    ("4:5".into(), tl!("4:5 portrait").into()),
                    ("source".into(), tl!("Same as the footage").into()),
                ],
                Some("style".into()),
            ),
        ));
        rows.push(Param::section(tl!("Planner")));
        let options = providers.iter().map(|(id, name)| (id.clone(), name.clone().into())).collect();
        rows.push(Param::new("provider", tl!("AI Model"), ParamKind::choice(options, Some(default.clone()))));
        rows.push(Param::new("model", tl!("Model Name"), ParamKind::text("")).tooltip(tl!("Leave empty for the provider's default model")));
        rows.push(Param::new("title", tl!("Opening Title"), ParamKind::text("")).not_remembered());
        rows.push(
            Param::new("notes", tl!("Instructions"), ParamKind::text(""))
                .not_remembered()
                .tooltip(tl!("Anything the AI should know: what matters, what to leave out, the mood")),
        );
        rows.push(Param::new("variation", tl!("Variation"), ParamKind::int(Some(0), Some(999), 0)).tooltip(tl!("Change it for another version of the edit")));
        rows.push(Param::section(tl!("Extras")));
        rows.push(
            Param::new("music", tl!("Background music where it fits"), ParamKind::bool(true))
                .tooltip(tl!("Music from your music folder, or music FilmCraft makes itself (free to use); quieter under speech")),
        );
        rows.push(
            Param::new("stickers", tl!("Meme stickers where they fit"), ParamKind::bool(true))
                .tooltip(tl!("FilmCraft's own text stickers or images from your sticker folder, on funny lines and action peaks")),
        );
        ParamDialog::new("aiAutoEdit", tl!("AI Auto Edit"), rows).accent_ok(true)
    });
    command_forms::open(app, ctx, form, Box::new(AutoEditOwner))
}

struct ReelsOwner {
    styles: Vec<String>,
}

impl FormOwner for ReelsOwner {
    fn accept(&mut self, app: &mut FilmcraftApp, ctx: &egui::Context, result: &ParamResult) -> Accepted {
        let f = &result.fields;
        let paths: Vec<String> =
            f.list("media").map(|l| l.iter().filter_map(|v| if let FieldValue::Text(t) = v { Some(t.clone()) } else { None }).collect()).unwrap_or_default();
        let styles: Vec<&String> = self.styles.iter().filter(|id| f.bool(&format!("style_{id}")).unwrap_or(true)).collect();
        if styles.is_empty() {
            return Accepted::Refused(tl!("Choose at least one kind of video").to_string());
        }
        let mut p = json!({
            "count": f.number("count").unwrap_or(5.0).clamp(1.0, 12.0) as u64,
            "styles": styles,
            "music": f.bool("music").unwrap_or(true),
            "variation": f.number("variation").unwrap_or(0.0).max(0.0) as u64,
            "export": f.bool("export").unwrap_or(false),
            "scale": if f.text("size") == Some("half") { 0.5 } else { 1.0 },
        });
        if !paths.is_empty() {
            p["paths"] = json!(paths);
        }
        if let Some(secs) = f.text("seconds").and_then(|x| x.parse::<f64>().ok()) {
            p["seconds"] = json!(secs);
        }
        if let Some(t) = f.text("title").map(str::trim).filter(|t| !t.is_empty()) {
            p["title"] = json!(t);
        }
        match app.session.execute("ai.generateReels", p) {
            Ok(_) => {
                result.remember(ctx);
                app.ui.status = tl!("Generating vertical videos: each opens as its own sequence when they are ready (Jobs shows the progress)").to_string();
                Accepted::Close
            }
            Err(e) => Accepted::Refused(e.to_string()),
        }
    }
}

/// Open Generate Vertical Videos….
pub fn open_reels(app: &mut FilmcraftApp, ctx: &egui::Context) -> Result<Value, String> {
    let info = app.session.execute("ai.reelStyles", json!({})).map_err(|e| e.to_string())?;
    let styles: Vec<(String, String, String, String)> = info["styles"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|s| {
                    let text = |k: &str| s[k].as_str().unwrap_or_default().to_string();
                    (text("id"), text("name"), text("description"), text("needs"))
                })
                .collect()
        })
        .unwrap_or_default();
    let ids: Vec<String> = styles.iter().map(|s| s.0.clone()).collect();
    let form = HostedParamDialog::new(ctx, "aiReels", DialogFields::new(), move |_| {
        let mut rows = vec![
            Param::section(tl!("Videos and Photos")),
            Param::files("media", tl!("Videos and Photos")).tooltip(tl!(
                "Add the videos and photos to make the vertical videos from. Leave the list empty to use what is selected in the Project panel, or else every video and photo in the project"
            )),
            Param::section(tl!("Vertical Videos to Make")),
            Param::new("count", tl!("How Many"), ParamKind::int(Some(1), Some(12), 5)).tooltip(tl!("Each one is a separate 9:16 video in its own sequence; the kinds below take turns")),
            Param::new(
                "seconds",
                tl!("Length"),
                ParamKind::choice(
                    vec![
                        ("style".into(), tl!("As each kind of video says").into()),
                        ("10".into(), tl!("About 10 seconds").into()),
                        ("15".into(), tl!("About 15 seconds").into()),
                        ("20".into(), tl!("About 20 seconds").into()),
                        ("30".into(), tl!("About 30 seconds").into()),
                        ("45".into(), tl!("About 45 seconds").into()),
                        ("60".into(), tl!("About 60 seconds").into()),
                    ],
                    Some("style".into()),
                ),
            ),
            Param::section(tl!("Kinds of Video")),
        ];
        for (id, name, description, needs) in &styles {
            let tip = match needs.as_str() {
                "photos" => format!("{description} ({})", tl!("needs photos")),
                "speech" => format!("{description} ({})", tl!("needs clips with speech")),
                _ => description.clone(),
            };
            rows.push(Param::new(format!("style_{id}"), name.clone(), ParamKind::bool(true)).tooltip(tip));
        }
        rows.push(Param::section(tl!("Extras")));
        rows.push(
            Param::new("title", tl!("Opening Text"), ParamKind::text(""))
                .not_remembered()
                .tooltip(tl!("Text over the first seconds of every video; leave empty for none")),
        );
        rows.push(
            Param::new("music", tl!("Music cut to the beat"), ParamKind::bool(true))
                .tooltip(tl!("Music FilmCraft makes itself (free to use); the pictures change on its beats")),
        );
        rows.push(
            Param::new("variation", tl!("Variation"), ParamKind::int(Some(0), Some(999), 0))
                .tooltip(tl!("Change it for other picks and other music from the same videos and photos")),
        );
        rows.push(
            Param::new("export", tl!("Also save each as an MP4"), ParamKind::bool(false))
                .tooltip(tl!("In a Vertical Videos folder beside the project, else in FilmCraft's data folder")),
        );
        rows.push(
            Param::new(
                "size",
                tl!("MP4 Size"),
                ParamKind::choice(vec![("full".into(), tl!("1080 × 1920").into()), ("half".into(), tl!("540 × 960 (faster)").into())], Some("full".into())),
            )
            .enabled_when_in("export", [FieldValue::Bool(true)]),
        );
        ParamDialog::new("aiReels", tl!("Generate Vertical Videos"), rows).accent_ok(true)
    });
    command_forms::open(app, ctx, form, Box::new(ReelsOwner { styles: ids }))
}

struct MatchOwner;

impl FormOwner for MatchOwner {
    fn accept(&mut self, app: &mut FilmcraftApp, ctx: &egui::Context, result: &ParamResult) -> Accepted {
        let f = &result.fields;
        let files = |key: &str| -> Vec<String> {
            f.list(key).map(|l| l.iter().filter_map(|v| if let FieldValue::Text(t) = v { Some(t.clone()) } else { None }).collect()).unwrap_or_default()
        };
        let reference = files("reference");
        let link = f.text("link").map(str::trim).filter(|t| !t.is_empty());
        let mut p = json!({
            "sound": f.text("sound").unwrap_or("mine"),
            "export": f.bool("export").unwrap_or(false),
            "scale": if f.text("size") == Some("half") { 0.5 } else { 1.0 },
        });
        match (reference.first(), link) {
            (Some(_), Some(_)) => return Accepted::Refused(tl!("Choose a reference file or paste a link, not both").to_string()),
            (Some(r), None) => p["reference"] = json!(r),
            (None, Some(l)) => p["url"] = json!(l),
            (None, None) => return Accepted::Refused(tl!("Choose the reference video, or paste a link to it").to_string()),
        }
        let videos = files("media");
        if !videos.is_empty() {
            p["paths"] = json!(videos);
        }
        if let Some(secs) = f.text("seconds").and_then(|x| x.parse::<f64>().ok()) {
            p["seconds"] = json!(secs);
        }
        if let Some(t) = f.text("title").map(str::trim).filter(|t| !t.is_empty()) {
            p["title"] = json!(t);
        }
        match app.session.execute("ai.matchReference", p) {
            Ok(_) => {
                result.remember(ctx);
                app.ui.status = tl!("Matching the reference: the video opens as its own sequence when it is ready (Jobs shows the progress)").to_string();
                Accepted::Close
            }
            Err(e) => Accepted::Refused(e.to_string()),
        }
    }
}

/// Open Match a Reference Video….
pub fn open_match(app: &mut FilmcraftApp, ctx: &egui::Context) -> Result<Value, String> {
    let form = HostedParamDialog::new(ctx, "aiMatch", DialogFields::new(), |_| {
        let rows = vec![
            Param::section(tl!("Reference")),
            Param::files("reference", tl!("Reference Video")).not_remembered().tooltip(tl!(
                "The video whose editing to copy: its shape, the length of every shot, how the shots change, the camera moves and the colour"
            )),
            Param::new("link", tl!("Or a Link to It"), ParamKind::text("")).not_remembered().tooltip(tl!(
                "A link to a video file, or to a page on a video site (pages need the free yt-dlp tool). Videos a site shows only to signed-in viewers can't be fetched: save them and choose the file"
            )),
            Param::section(tl!("Your Videos")),
            Param::files("media", tl!("Videos to Edit"))
                .not_remembered()
                .tooltip(tl!("Leave the list empty to use the videos selected in the Project panel, or else every video in the project but the reference")),
            Param::section(tl!("The Video")),
            Param::new(
                "seconds",
                tl!("Length"),
                ParamKind::choice(
                    vec![
                        ("reference".into(), tl!("As long as the reference").into()),
                        ("10".into(), tl!("About 10 seconds").into()),
                        ("15".into(), tl!("About 15 seconds").into()),
                        ("30".into(), tl!("About 30 seconds").into()),
                        ("60".into(), tl!("About 60 seconds").into()),
                    ],
                    Some("reference".into()),
                ),
            ),
            Param::new(
                "sound",
                tl!("Sound"),
                ParamKind::choice(
                    vec![
                        ("mine".into(), tl!("My videos' own sound").into()),
                        ("reference".into(), tl!("The reference's sound").into()),
                        ("none".into(), tl!("No sound").into()),
                    ],
                    Some("mine".into()),
                ),
            ),
            Param::new("title", tl!("Opening Text"), ParamKind::text("")).not_remembered().tooltip(tl!("Text over the first seconds; leave empty for none")),
            Param::new("export", tl!("Also save it as an MP4"), ParamKind::bool(false))
                .tooltip(tl!("In a Matched Videos folder beside the project, else in FilmCraft's data folder")),
            Param::new(
                "size",
                tl!("MP4 Size"),
                ParamKind::choice(vec![("full".into(), tl!("Full size").into()), ("half".into(), tl!("Half size (faster)").into())], Some("full".into())),
            )
            .enabled_when_in("export", [FieldValue::Bool(true)]),
        ];
        ParamDialog::new("aiMatch", tl!("Match a Reference Video"), rows).accent_ok(true)
    });
    command_forms::open(app, ctx, form, Box::new(MatchOwner))
}

struct ProvidersOwner;

impl FormOwner for ProvidersOwner {
    fn accept(&mut self, app: &mut FilmcraftApp, ctx: &egui::Context, result: &ParamResult) -> Accepted {
        let f = &result.fields;
        let provider = f.text("provider").unwrap_or("builtin").to_string();
        let mut p = json!({"provider": provider, "makeDefault": f.bool("makeDefault").unwrap_or(true)});
        // an empty field keeps what is saved; "default" goes back to the provider's own
        for (field, key) in [("apiKey", "apiKey"), ("model", "model"), ("baseUrl", "baseUrl")] {
            if let Some(v) = f.text(field).map(str::trim).filter(|v| !v.is_empty()) {
                p[key] = json!(if v.eq_ignore_ascii_case("default") || v == "-" { "" } else { v });
            }
        }
        if let Err(e) = app.session.execute("ai.setProvider", p) {
            return Accepted::Refused(e.to_string());
        }
        let mut lib = json!({});
        for key in ["musicFolder", "stickerFolder"] {
            if let Some(v) = f.text(key) {
                lib[key] = json!(v.trim());
            }
        }
        if let Err(e) = app.session.execute("ai.setLibrary", lib) {
            return Accepted::Refused(e.to_string());
        }
        result.remember(ctx);
        app.ui.status = tl!("AI settings saved").to_string();
        Accepted::Close
    }
}

/// Open AI Providers….
pub fn open_providers(app: &mut FilmcraftApp, ctx: &egui::Context) -> Result<Value, String> {
    let info = app.session.execute("ai.providers", json!({"check": cfg!(target_os = "macos")})).map_err(|e| e.to_string())?;
    let default = info["default"].as_str().unwrap_or("builtin").to_string();
    let list: Vec<Value> = info["providers"].as_array().cloned().unwrap_or_default();
    let mut status = Vec::new();
    for p in &list {
        let name = p["name"].as_str().unwrap_or_default();
        let line = if p["id"] == "apple" {
            match (p["available"].as_bool(), p["ready"].as_bool()) {
                (Some(false), _) => format!("{name}: {}", tl!("Mac only")),
                (_, Some(true)) => format!("{name}: {}", tl!("ready")),
                _ => format!("{name}: {}", p["reason"].as_str().unwrap_or("helper not installed (see tools/apple-ai-helper)")),
            }
        } else if p["needsKey"].as_bool() == Some(true) {
            match p["keyFrom"].as_str() {
                Some(from) => format!("{name}: {} ({from}), {}", tl!("key set"), p["model"].as_str().unwrap_or_default()),
                None => format!("{name}: {}", tl!("no key")),
            }
        } else {
            continue;
        };
        status.push(line);
    }
    let music = info["musicFolder"].as_str().unwrap_or_default().to_string();
    let stickers = info["stickerFolder"].as_str().unwrap_or_default().to_string();
    let options: Vec<(String, String)> =
        list.iter().map(|p| (p["id"].as_str().unwrap_or_default().to_string(), p["name"].as_str().unwrap_or_default().to_string())).collect();
    let form = HostedParamDialog::new(ctx, "aiProviders", DialogFields::new(), move |_| {
        let rows = vec![
            Param::new("provider", tl!("Provider"), ParamKind::choice(options.iter().map(|(id, n)| (id.clone(), n.clone().into())).collect(), Some(default.clone()))),
            Param::new("apiKey", tl!("API Key"), ParamKind::text(""))
                .not_remembered()
                .tooltip(tl!("Saved in FilmCraft's data folder, readable only by you; leave empty to keep the saved key, or type default to forget it. Environment variables such as GEMINI_API_KEY, ANTHROPIC_API_KEY and OPENAI_API_KEY work too")),
            Param::new("model", tl!("Model Name"), ParamKind::text("")).not_remembered().tooltip(tl!("Leave empty to keep it; type default for the provider's default model")),
            Param::new("baseUrl", tl!("Server Address"), ParamKind::text(""))
                .not_remembered()
                .tooltip(tl!("For Ollama on another computer or an OpenAI-compatible server (LM Studio, OpenRouter, Groq…)")),
            Param::new("makeDefault", tl!("Use this provider by default"), ParamKind::bool(true)),
            Param::section(tl!("Your own music and stickers")),
            Param::new("musicFolder", tl!("Music Folder"), ParamKind::text(music.clone()))
                .not_remembered()
                .tooltip(tl!("Music you have the right to use; folder and file names with a mood (upbeat, chill, epic…) help the AI choose")),
            Param::new("stickerFolder", tl!("Sticker Folder"), ParamKind::text(stickers.clone())).not_remembered().tooltip(tl!("PNG, GIF or WebP stickers you have the right to use")),
            Param::section(tl!("Status")),
            Param::read_only_text("status", "", status.join("\n")).full_width(),
        ];
        ParamDialog::new("aiProviders", tl!("AI Providers"), rows).accent_ok(true)
    });
    command_forms::open(app, ctx, form, Box::new(ProvidersOwner))
}
