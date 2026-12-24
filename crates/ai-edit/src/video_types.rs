//! Video types: the kinds of video people make for video sharing sites (a Short, a vlog, a
//! tutorial, a review, a full podcast episode…), each as a recipe on top of the editing styles.
//!
//! A video type says which style mix cuts it, the frame shape, a typical length, how the opening
//! hook works, the planner instructions that make the edit fit the format, and what the upload
//! needs: chapters, an end screen, captions, and the shape of the title and description. The
//! recipes follow how such videos are usually cut and posted; the posting rules they check are in
//! [`crate::upload_kit`].

use crate::styles::{self, Aspect, StyleParams, StyleWeight};

/// One video type.
#[derive(Clone, Debug)]
pub struct VideoType {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// The style mix that cuts it (`vlog:70,travel:30`).
    pub style: &'static str,
    pub aspect: Aspect,
    /// Typical length of the finished video, seconds (the footage may be shorter).
    pub target_seconds: f64,
    /// How long the opening hook lasts, seconds: the part that has to make people stay.
    pub hook_seconds: f64,
    /// Instructions for the planner, added before the user's own.
    pub guidance: &'static str,
    /// The video is long enough and sectioned enough for chapters.
    pub chapters: bool,
    /// Leave room for an end screen (the last 5 to 20 seconds of a video of 25 seconds or more).
    pub end_screen: bool,
    /// Captions on by default.
    pub captions: bool,
    /// Never cut inside a sentence and leave out the silences of people talking, whatever the
    /// style mix would do.
    pub keep_speech: bool,
    /// Seconds of the strongest moments replayed at the start as a cold open (0 for none).
    pub teaser_seconds: f64,
    /// One continuous stretch of talk, not lines from all over the footage.
    pub one_moment: bool,
    /// Calm and steady: long shots, no speed changes, no punch-ins.
    pub steady: bool,
    /// The footage's own song plays whole and the pictures are cut on its beats.
    pub keep_song: bool,
    /// Highlights told in order with the big moments replayed in slow motion, never sped up.
    pub replays: bool,
    /// Words that mark the line to open on (the result of a tutorial, the reveal of an unboxing).
    pub hook_words: &'static [&'static str],
    /// A scripted scene in several takes: dialogue cut back and forth in speaking order.
    pub dialogue: bool,
    /// Title patterns for the built-in drafts; `{topic}` is the subject.
    pub titles: &'static [&'static str],
    /// Words that suit this type's tags.
    pub tags: &'static [&'static str],
    /// What makes a good thumbnail for it.
    pub thumbnail: &'static str,
}

impl VideoType {
    /// A vertical (or square) video short enough to count as a Short.
    pub fn is_short(&self) -> bool {
        matches!(self.aspect, Aspect::Vertical | Aspect::Square)
    }

    /// The style mix of this type, parsed.
    pub fn weights(&self) -> Vec<StyleWeight> {
        styles::parse_mix(self.style).unwrap_or_default()
    }

    /// What the type says about cutting, over any style: whole sentences, the cold open and one
    /// continuous moment.
    pub fn shape(&self, p: &mut StyleParams) {
        p.keep_speech |= self.keep_speech;
        p.teaser_seconds = self.teaser_seconds;
        p.one_moment = self.one_moment;
        if self.steady {
            p.shot_seconds = p.shot_seconds.max(8.0);
            p.max_shot_seconds = p.max_shot_seconds.max(p.shot_seconds * 2.0);
            p.min_shot_seconds = p.min_shot_seconds.max(3.0);
            (p.slow_rate, p.fast_rate, p.zoom_rate, p.sticker_rate) = (0.0, 0.0, 0.0, 0.0);
            p.transitions.retain(|(t, _)| t == "cut" || t == "cross_dissolve");
        }
        p.keep_song = self.keep_song;
        if self.replays {
            // the run in order, the big moments slowed down, nothing fast-forwarded
            p.fast_rate = 0.0;
            p.slow_rate = p.slow_rate.max(0.3);
            p.chronological = p.chronological.max(0.6);
        }
        p.hook_words = self.hook_words.iter().map(|w| (*w).to_string()).collect();
        p.dialogue = self.dialogue;
        if self.dialogue {
            // a scene keeps its own sound and pictures: no added music, stickers, speed changes or punch-ins
            p.music_coverage = 0.0;
            (p.slow_rate, p.fast_rate, p.zoom_rate, p.sticker_rate) = (0.0, 0.0, 0.0, 0.0);
        }
    }

    /// The mixed style with this type's frame shape, length and captions.
    pub fn style_params(&self) -> Option<StyleParams> {
        let mut p = styles::mix(&self.weights())?;
        p.aspect = self.aspect;
        p.target_seconds = self.target_seconds;
        p.captions = self.captions;
        self.shape(&mut p);
        Some(p)
    }
}

/// All video types, in menu order.
pub fn video_types() -> Vec<VideoType> {
    vec![
        VideoType {
            id: "short",
            name: "Short (vertical, up to 3 minutes)",
            description: "A vertical short: a hook in the first two seconds, a fast steady pace, captions all the way and a loop-friendly ending",
            style: "shorts:70,reels:30",
            aspect: Aspect::Vertical,
            target_seconds: 45.0,
            hook_seconds: 2.0,
            guidance: "This is a vertical Short. The first two seconds must grab attention: open on the most surprising, funny or impressive moment, not on an introduction. Keep it tight, one idea only, no slow build-up, and end on a moment that flows back into the start so it loops.",
            chapters: false,
            end_screen: false,
            captions: true,
            keep_speech: true,
            teaser_seconds: 4.0,
            one_moment: true,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["Wait for the end: {topic}", "{topic} in 60 seconds", "This surprised me: {topic}"],
            tags: &["shorts", "short video", "viral"],
            thumbnail: "A clear face or the key moment, vertical; Shorts use a frame of the video",
        },
        VideoType {
            id: "vlog",
            name: "Vlog / day in my life",
            description: "A personal vlog: a teaser of the day's best moment, then the day in order with talking parts kept whole and B-roll between them",
            style: "vlog:70,travel:30",
            aspect: Aspect::Wide,
            target_seconds: 600.0,
            hook_seconds: 15.0,
            guidance: "This is a vlog. Open with a 10 to 15 second teaser of the best moment of the day, then tell the day in order. Keep talking-to-camera parts whole, cover jumps with B-roll, and let quieter moments breathe with music.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 12.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["A day in my life: {topic}", "{topic} | vlog", "{topic}: what really happened"],
            tags: &["vlog", "day in my life", "daily vlog", "lifestyle"],
            thumbnail: "Your face with a clear emotion next to the day's most interesting place or thing",
        },
        VideoType {
            id: "travel_vlog",
            name: "Travel vlog",
            description: "A trip told as a story: an opening montage of the best places, then the journey in order with places, food and people",
            style: "travel:60,vlog:25,cinematic:15",
            aspect: Aspect::Wide,
            target_seconds: 720.0,
            hook_seconds: 20.0,
            guidance: "This is a travel vlog. Open with a 15 to 20 second montage of the most beautiful shots on music, then follow the trip in order. Group shots by place, so each place can be a chapter; keep spoken tips whole.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["{topic} | travel vlog", "{topic}: what to see and do", "First time: {topic}", "{topic} | travel guide"],
            tags: &["travel vlog", "travel", "travel guide", "trip"],
            thumbnail: "The most striking landscape or landmark, bright and colourful, with you in it",
        },
        VideoType {
            id: "tutorial",
            name: "Tutorial / how-to",
            description: "Step by step: the finished result first, then each step in order with every spoken instruction kept whole",
            style: "documentary:50,podcast:30,vlog:20",
            aspect: Aspect::Wide,
            target_seconds: 480.0,
            hook_seconds: 15.0,
            guidance: "This is a tutorial. Show the finished result in the first 15 seconds, then go step by step in recorded order. Never cut inside a spoken instruction, keep close-ups of the hands or screen, no stickers, music low under speech. Each step is a chapter.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 6.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &["result", "finished", "final"],
            dialogue: false,
            titles: &["{topic}: step by step", "{topic} tutorial for beginners", "{topic}, the easy way", "{topic}: complete guide"],
            tags: &["tutorial", "how to", "step by step", "beginners guide"],
            thumbnail: "The finished result, big and clear, with a short promise like EASY or 5 MIN",
        },
        VideoType {
            id: "review",
            name: "Review / \"I tried\"",
            description: "An honest review: the verdict teased up front, close-ups of the product, the good and the bad, then the verdict",
            style: "vlog:50,documentary:30,cinematic:20",
            aspect: Aspect::Wide,
            target_seconds: 540.0,
            hook_seconds: 15.0,
            guidance: "This is a review. Tease the verdict in the first 15 seconds without giving it away, then cover what it is, close-ups and details, the good points, the bad points and the final verdict. Keep opinions whole; cut to product close-ups while the speaker talks.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &["verdict"],
            dialogue: false,
            titles: &["{topic} review: worth it?", "I tried {topic} for a week", "{topic}: the honest truth", "Don't buy {topic} before watching this"],
            tags: &["review", "honest review", "worth it", "unboxing"],
            thumbnail: "The product held up close next to your reaction, with a one-word verdict",
        },
        VideoType {
            id: "unboxing",
            name: "Unboxing / first look",
            description: "A first look: the box, the reveal moment, close-ups of every part and first impressions",
            style: "vlog:50,cinematic:30,shorts:20",
            aspect: Aspect::Wide,
            target_seconds: 360.0,
            hook_seconds: 10.0,
            guidance: "This is an unboxing. Flash the reveal moment in the opening seconds, then go from the closed box to the reveal to close-ups of each part and first impressions. Slow motion on the reveal, punch-ins on details.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 8.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &["here it is", "wait for it", "reveal"],
            dialogue: false,
            titles: &["Unboxing {topic}", "{topic} first look", "{topic}: what's in the box?"],
            tags: &["unboxing", "first look", "first impressions"],
            thumbnail: "The product half out of the box with a surprised face",
        },
        VideoType {
            id: "reaction",
            name: "Reaction / commentary",
            description: "Reactions and commentary: the biggest reaction first, then the reactions in order with the commentary kept whole",
            style: "podcast:60,vlog:40",
            aspect: Aspect::Wide,
            target_seconds: 600.0,
            hook_seconds: 10.0,
            guidance: "This is a reaction or commentary video. Open on the biggest reaction, then keep reactions in order. Cut dead air and pauses, keep each comment whole, punch in on strong reactions. Only use footage the creator filmed themselves.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 8.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["Reacting to {topic}", "My honest reaction to {topic}", "{topic} - reaction"],
            tags: &["reaction", "commentary", "reacting"],
            thumbnail: "Your strongest reaction face, big, with the topic beside it",
        },
        VideoType {
            id: "podcast",
            name: "Podcast episode (full)",
            description: "A full episode: a cold open with the best 30 to 60 seconds, then the conversation in order with silences trimmed",
            style: "podcast:100",
            aspect: Aspect::Wide,
            target_seconds: 3600.0,
            hook_seconds: 45.0,
            guidance: "This is a full podcast episode. Open with a 30 to 60 second cold open of the most interesting exchange, then the whole conversation in order. Cut long silences and false starts only; never cut inside an answer. Each topic is a chapter.",
            chapters: true,
            end_screen: true,
            captions: false,
            keep_speech: true,
            teaser_seconds: 45.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["{topic} | podcast", "{topic}: the full conversation", "We need to talk about {topic}"],
            tags: &["podcast", "full episode", "interview", "conversation"],
            thumbnail: "The guest's face and yours with a short quote of the episode's strongest line",
        },
        VideoType {
            id: "podcast_clips",
            name: "Podcast clip (vertical)",
            description: "One strong moment of a conversation as a vertical clip: the punchline first, captions word by word",
            style: "podcast_clip:100",
            aspect: Aspect::Vertical,
            target_seconds: 60.0,
            hook_seconds: 3.0,
            guidance: "This is a vertical clip from a podcast. Pick the single strongest, most quotable exchange; open on its boldest line, keep the speaker centred and captioned, and stop right after the payoff.",
            chapters: false,
            end_screen: false,
            captions: true,
            keep_speech: true,
            teaser_seconds: 5.0,
            one_moment: true,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["\"{topic}\"", "The truth about {topic}"],
            tags: &["podcast clips", "shorts", "podcast"],
            thumbnail: "The speaker mid-sentence with the quote as text",
        },
        VideoType {
            id: "gaming",
            name: "Gaming highlights",
            description: "The best plays and funniest moments, fast cuts on the action, replays in slow motion and hype stickers",
            style: "sports:50,music_video:30,reels:20",
            aspect: Aspect::Wide,
            target_seconds: 600.0,
            hook_seconds: 10.0,
            guidance: "These are gaming highlights. Open on the best play, then the highlights from good to best. Cut waiting and menus, replay the big moments in slow motion, keep funny voice lines whole, add hype stickers on the peaks.",
            chapters: true,
            end_screen: true,
            captions: false,
            keep_speech: true,
            teaser_seconds: 10.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: true,
            hook_words: &[],
            dialogue: false,
            titles: &["{topic} highlights", "My best {topic} moments", "{topic}: the best plays"],
            tags: &["gaming", "highlights", "gameplay", "funny moments"],
            thumbnail: "The most dramatic game moment with your reaction in a corner",
        },
        VideoType {
            id: "listicle",
            name: "Top list (\"10 things…\")",
            description: "A list video: a teaser of the best item, then the items one by one, each a chapter, best last",
            style: "documentary:50,vlog:30,shorts:20",
            aspect: Aspect::Wide,
            target_seconds: 600.0,
            hook_seconds: 15.0,
            guidance: "This is a list video. Tease the number one item in the opening, then present the items one by one with a clear title on each, saving the best for last. Each item is a chapter; keep each item's explanation whole.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &["surprise", "by the end"],
            dialogue: false,
            titles: &["{topic}, ranked", "{topic} you need to know", "{topic}: from worst to best"],
            tags: &["top 10", "list", "ranking", "best"],
            thumbnail: "The best item big with a number on it",
        },
        VideoType {
            id: "challenge",
            name: "Challenge",
            description: "A challenge: the stakes in the first seconds, rising tension, the outcome near the end",
            style: "vlog:50,sports:30,reels:20",
            aspect: Aspect::Wide,
            target_seconds: 840.0,
            hook_seconds: 15.0,
            guidance: "This is a challenge video. State the challenge and the stakes in the first seconds, flash a glimpse of the climax, then build tension in order and keep the outcome for the end. Speed up the slow parts, stickers on funny moments.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &["challenge", "if i fail"],
            dialogue: false,
            titles: &["I tried the {topic} challenge", "{topic} challenge", "Can I do it? {topic}"],
            tags: &["challenge", "24 hours", "experiment"],
            thumbnail: "The challenge in one picture with high stakes, faces showing emotion",
        },
        VideoType {
            id: "documentary",
            name: "Documentary / video essay",
            description: "A story with a question up front, calm cinematic pacing, narration kept whole and B-roll under it",
            style: "documentary:70,cinematic:30",
            aspect: Aspect::Wide,
            target_seconds: 1200.0,
            hook_seconds: 30.0,
            guidance: "This is a documentary or video essay. Open with a question or a striking scene that sets up the story, then build it in acts. Keep narration and interviews whole, cover them with B-roll, use calm dissolves between acts. Each act is a chapter.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["The story of {topic}", "Why {topic} matters", "{topic}: explained"],
            tags: &["documentary", "video essay", "explained", "story"],
            thumbnail: "One striking, cinematic image with a short intriguing text",
        },
        VideoType {
            id: "music_video",
            name: "Music video",
            description: "Cut on the beat with performance shots and B-roll, a strong look and no captions",
            style: "music_video:100",
            aspect: Aspect::Wide,
            target_seconds: 240.0,
            hook_seconds: 5.0,
            guidance: "This is a music video. Cut on the beat, alternate performance and B-roll, use the strongest look, no stickers.",
            chapters: false,
            end_screen: true,
            captions: false,
            keep_speech: false,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: false,
            keep_song: true,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["{topic} (Official Music Video)", "{topic} - music video"],
            tags: &["music video", "music", "song"],
            thumbnail: "The artist in the video's look, clean, with the song name",
        },
        VideoType {
            id: "live_highlights",
            name: "Livestream highlights",
            description: "The best moments of a long stream: the funniest or biggest moment first, dead time removed",
            style: "podcast_clip:40,sports:40,reels:20",
            aspect: Aspect::Wide,
            target_seconds: 600.0,
            hook_seconds: 10.0,
            guidance: "These are livestream highlights. Find the funniest, loudest and most surprising moments, open on the best, drop waiting and dead time, keep each moment's setup and payoff together.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: true,
            hook_words: &[],
            dialogue: false,
            titles: &["{topic} stream highlights", "Best of {topic} live", "{topic}: the stream that went wrong"],
            tags: &["stream highlights", "livestream", "best moments"],
            thumbnail: "The biggest reaction of the stream",
        },
        VideoType {
            id: "with_me",
            name: "\"With me\" (study, cook, work with me)",
            description: "Calm and long: few cuts, gentle transitions, soft music all the way, no stickers",
            style: "vlog:60,cinematic:40",
            aspect: Aspect::Wide,
            target_seconds: 1800.0,
            hook_seconds: 20.0,
            guidance: "This is a calm 'with me' video (study, cook or work with me). Long shots, gentle dissolves, soft music the whole way, in recorded order, no stickers, no fast cuts.",
            chapters: true,
            end_screen: true,
            captions: false,
            keep_speech: true,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: true,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["{topic} with me", "Calm {topic} with me", "{topic} with me (real time)"],
            tags: &["with me", "relaxing", "ambient", "real time"],
            thumbnail: "A cosy, calm, well-lit scene of the activity",
        },
        VideoType {
            id: "behind_the_scenes",
            name: "Behind the scenes",
            description: "How something was made: the finished thing first, then the making in order with the honest moments kept",
            style: "vlog:50,documentary:50",
            aspect: Aspect::Wide,
            target_seconds: 480.0,
            hook_seconds: 10.0,
            guidance: "This is a behind-the-scenes video. Show the finished result first, then the making in order, keeping honest and funny moments and mistakes.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &["finished", "final"],
            dialogue: false,
            titles: &["Behind the scenes: {topic}", "How we made {topic}", "Making {topic}"],
            tags: &["behind the scenes", "making of", "bts"],
            thumbnail: "The set or workspace with the finished thing",
        },
        VideoType {
            id: "event_film",
            name: "Wedding / event film",
            description: "A cinematic event film: a trailer-like opening, then the day in order with vows and speeches kept",
            style: "wedding:80,cinematic:20",
            aspect: Aspect::Wide,
            target_seconds: 600.0,
            hook_seconds: 30.0,
            guidance: "This is a wedding or event film. Open with a short trailer of the most emotional moments on music, then the day in order. Keep vows and speeches whole, slow motion on emotional moments, soft dissolves.",
            chapters: true,
            end_screen: false,
            captions: false,
            keep_speech: true,
            teaser_seconds: 20.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["{topic} | wedding film", "{topic} - highlights", "{topic}: our day"],
            tags: &["wedding film", "wedding highlights", "event"],
            thumbnail: "The couple or the main moment, warm and cinematic",
        },
        VideoType {
            id: "film_scene",
            name: "Film scene / short film",
            description: "A scripted scene shot in several takes: the establishing shots, then the dialogue cut back and forth in speaking order with the reactions between lines",
            style: "cinematic:80,documentary:20",
            aspect: Aspect::Wide,
            target_seconds: 300.0,
            hook_seconds: 10.0,
            guidance: "This is a scripted film scene covered by several takes or camera angles. Open on the establishing shots, then cut the dialogue back and forth between the people in the order they speak, one line each, with reaction shots and cutaways between lines. Keep every line whole and the performances at normal speed, use plain cuts inside the dialogue, no effects, stickers or punch-ins.",
            chapters: false,
            end_screen: false,
            captions: true,
            keep_speech: true,
            teaser_seconds: 0.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: true,
            titles: &["{topic} | short film", "{topic}: a scene", "{topic} (short film)"],
            tags: &["short film", "film scene", "cinematic", "drama"],
            thumbnail: "A close-up of a face at the scene's turning point",
        },
        VideoType {
            id: "ride_vlog",
            name: "Ride / moto vlog",
            description: "A ride: the best stretch of road first, then the route with the rider's commentary and scenic stops",
            style: "riding:70,vlog:30",
            aspect: Aspect::Wide,
            target_seconds: 900.0,
            hook_seconds: 15.0,
            guidance: "This is a ride vlog. Open on the most thrilling stretch of road, then follow the route in order; keep the rider's commentary whole, speed up long straight stretches, slow motion on curves and scenery.",
            chapters: true,
            end_screen: true,
            captions: true,
            keep_speech: true,
            teaser_seconds: 15.0,
            one_moment: false,
            steady: false,
            keep_song: false,
            replays: false,
            hook_words: &[],
            dialogue: false,
            titles: &["{topic} ride", "Riding to {topic}", "{topic} | moto vlog"],
            tags: &["moto vlog", "ride", "motorcycle", "road trip"],
            thumbnail: "The bike on the most scenic road",
        },
    ]
}

/// The video type with this id (case and `-`/`_`/space insensitive) or a close name.
pub fn find(id: &str) -> Option<VideoType> {
    let key: String = id.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let aliases: &[(&str, &str)] = &[
        ("shorts", "short"),
        ("youtubeshorts", "short"),
        ("reel", "short"),
        ("dayinmylife", "vlog"),
        ("travel", "travel_vlog"),
        ("howto", "tutorial"),
        ("guide", "tutorial"),
        ("itried", "review"),
        ("firstlook", "unboxing"),
        ("commentary", "reaction"),
        ("episode", "podcast"),
        ("podcastclip", "podcast_clips"),
        ("clips", "podcast_clips"),
        ("game", "gaming"),
        ("top10", "listicle"),
        ("list", "listicle"),
        ("essay", "documentary"),
        ("videoessay", "documentary"),
        ("music", "music_video"),
        ("stream", "live_highlights"),
        ("livestream", "live_highlights"),
        ("studywithme", "with_me"),
        ("bts", "behind_the_scenes"),
        ("wedding", "event_film"),
        ("marriage", "event_film"),
        ("riding", "ride_vlog"),
        ("motovlog", "ride_vlog"),
        ("scene", "film_scene"),
        ("shortfilm", "film_scene"),
        ("film", "film_scene"),
    ];
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let key = aliases.iter().find(|(a, _)| *a == key).map(|(_, to)| norm(to)).unwrap_or(key);
    video_types().into_iter().find(|t| norm(t.id) == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_cuts_with_known_styles_and_is_found_by_its_id() {
        for t in video_types() {
            assert_eq!(find(t.id).map(|f| f.id), Some(t.id));
            assert!(styles::parse_mix(t.style).is_ok(), "{}: {}", t.id, t.style);
            assert!(t.style_params().is_some(), "{}", t.id);
            assert!(t.titles.iter().all(|p| p.contains("{topic}")), "{}", t.id);
            assert!(t.hook_seconds < t.target_seconds, "{}", t.id);
        }
    }

    #[test]
    fn a_type_sets_its_own_frame_and_length_whatever_its_styles_say() {
        // the podcast clip style is vertical; a full episode built on podcast stays wide and long
        let ep = find("podcast").and_then(|t| t.style_params());
        let clip = find("podcast clip").and_then(|t| t.style_params());
        let (Some(ep), Some(clip)) = (ep, clip) else { panic!("types missing") };
        assert_eq!(ep.aspect, Aspect::Wide);
        assert_eq!(clip.aspect, Aspect::Vertical);
        assert!(ep.target_seconds > clip.target_seconds);
    }
}
