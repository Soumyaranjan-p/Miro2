//! Synced lyrics for whatever the desktop is playing.
//!
//! SMTC gives us a title, an artist and a duration, and LRCLIB
//! (<https://lrclib.net>) keeps a community database of time-stamped LRC. We
//! fetch off the media thread so a slow network never stutters the scrubber,
//! convert the LRC into `{ atMs, text }` lines, and publish `lyrics:update`.
//!
//! Transport is WinHTTP rather than an HTTP crate: this is a Windows-only app
//! that already links the `windows` crate, and WinHTTP uses the system TLS
//! stack, so no certificate bundle ships with Miro and no dependency tree is
//! added for one endpoint.
//!
//! Results are cached per track for the life of the process. A miss and a
//! parse failure are cached too (the track genuinely has no synced lyrics);
//! a transport failure is not, so a dropped connection retries next time the
//! track comes around instead of poisoning the cache.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use serde::Deserialize;
use tauri::{AppHandle, Emitter};
use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR};

use crate::ipc::types::{LyricLine, LyricsState, MediaState};

const HOST: &str = "lrclib.net";
/// LRCLIB responses are a few tens of KB; anything huge is a captive portal.
const MAX_BODY_BYTES: usize = 512 * 1024;

/// What the media thread asks for: one track, or `None` when playback stops.
pub struct TrackQuery {
    key: String,
    title: String,
    artist: String,
    duration_ms: u64,
}

/// A stable identity for a track. The duration is deliberately left out: SMTC
/// often reports 0 until the timeline is ready, and hashing it in would refetch
/// the same song once the duration lands.
pub fn track_key(media: &MediaState) -> String {
    format!(
        "{}\u{1}{}\u{1}{}",
        media.session_id, media.title, media.artist
    )
}

impl TrackQuery {
    fn from_media(media: &MediaState) -> Self {
        Self {
            key: track_key(media),
            title: media.title.clone(),
            artist: media.artist.clone(),
            duration_ms: media.duration_ms,
        }
    }
}

/// Managed handle: the media thread pushes track changes here, and the
/// `app_snapshot` command reads the last published state back out.
pub struct LyricsRuntime {
    tx: Mutex<Sender<Option<TrackQuery>>>,
    current: Arc<Mutex<LyricsState>>,
}

impl LyricsRuntime {
    pub fn new(tx: Sender<Option<TrackQuery>>) -> Self {
        Self {
            tx: Mutex::new(tx),
            current: Arc::new(Mutex::new(idle())),
        }
    }

    /// The shared slot the worker publishes into.
    pub fn shared(&self) -> Arc<Mutex<LyricsState>> {
        Arc::clone(&self.current)
    }

    /// Best-effort: a full channel or a dead worker must never stall media.
    pub fn track(&self, media: Option<&MediaState>) {
        let request = media.map(TrackQuery::from_media);
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(request);
        }
    }

    pub fn snapshot(&self) -> LyricsState {
        self.current
            .lock()
            .map(|state| state.clone())
            .unwrap_or_else(|_| idle())
    }
}

pub fn spawn(app: AppHandle, rx: Receiver<Option<TrackQuery>>, current: Arc<Mutex<LyricsState>>) {
    thread::Builder::new()
        .name(String::from("miro-lyrics"))
        .spawn(move || run(app, rx, current))
        .expect("failed to start the lyrics thread");
}

fn run(app: AppHandle, rx: Receiver<Option<TrackQuery>>, current: Arc<Mutex<LyricsState>>) {
    let mut cache: HashMap<String, LyricsState> = HashMap::new();
    let mut last_key: Option<String> = None;

    while let Ok(mut request) = rx.recv() {
        // A fetch can take seconds; collapse the backlog so only the newest
        // track survives instead of walking through every song skipped past.
        while let Ok(newer) = rx.try_recv() {
            request = newer;
        }

        let Some(query) = request else {
            if last_key.take().is_some() {
                publish(&app, &current, idle());
            }
            continue;
        };

        if last_key.as_deref() == Some(query.key.as_str()) {
            continue;
        }
        last_key = Some(query.key.clone());

        if let Some(cached) = cache.get(&query.key) {
            publish(&app, &current, cached.clone());
            continue;
        }

        publish(&app, &current, loading(&query.key));
        let state = fetch(&query);
        if matches!(state.status.as_str(), "ready" | "empty") {
            cache.insert(query.key.clone(), state.clone());
        }
        publish(&app, &current, state);
    }
}

fn publish(app: &AppHandle, current: &Arc<Mutex<LyricsState>>, state: LyricsState) {
    if let Ok(mut slot) = current.lock() {
        *slot = state.clone();
    }
    let _ = app.emit("lyrics:update", state);
}

fn idle() -> LyricsState {
    LyricsState {
        track_key: None,
        status: String::from("idle"),
        lines: Vec::new(),
        active_index: 0,
    }
}

fn loading(key: &str) -> LyricsState {
    LyricsState {
        track_key: Some(key.to_string()),
        status: String::from("loading"),
        lines: Vec::new(),
        active_index: 0,
    }
}

fn empty(key: &str) -> LyricsState {
    LyricsState {
        track_key: Some(key.to_string()),
        status: String::from("empty"),
        lines: Vec::new(),
        active_index: 0,
    }
}

/* ── LRCLIB ── */

#[derive(Clone, Debug, Deserialize)]
struct LrcLibTrack {
    #[serde(default)]
    instrumental: Option<bool>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default, rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
}

#[derive(Clone)]
struct Candidate {
    title: String,
    artist: String,
}

enum Outcome {
    Track(LrcLibTrack),
    Miss,
    Failed,
}

fn fetch(query: &TrackQuery) -> LyricsState {
    let candidates = candidates(query);

    for candidate in candidates.iter().take(3) {
        match api_get(candidate, query.duration_ms) {
            Outcome::Track(track) => return state_from_track(&query.key, track),
            Outcome::Failed => return error(&query.key),
            Outcome::Miss => {}
        }
    }

    for candidate in candidates.iter().take(2) {
        match api_search(candidate, query.duration_ms) {
            Outcome::Track(track) => return state_from_track(&query.key, track),
            Outcome::Failed => return error(&query.key),
            Outcome::Miss => {}
        }
    }

    empty(&query.key)
}

fn error(key: &str) -> LyricsState {
    LyricsState {
        track_key: Some(key.to_string()),
        status: String::from("error"),
        lines: Vec::new(),
        active_index: 0,
    }
}

fn state_from_track(key: &str, track: LrcLibTrack) -> LyricsState {
    if track.instrumental.unwrap_or(false) {
        return empty(key);
    }
    let lines = track
        .synced_lyrics
        .as_deref()
        .map(parse_lrc)
        .unwrap_or_default();
    if lines.is_empty() {
        return empty(key);
    }
    LyricsState {
        track_key: Some(key.to_string()),
        status: String::from("ready"),
        lines,
        active_index: 0,
    }
}

fn api_get(candidate: &Candidate, duration_ms: u64) -> Outcome {
    let mut path = format!(
        "/api/get?track_name={}&artist_name={}",
        encode(&candidate.title),
        encode(&candidate.artist),
    );
    if duration_ms > 0 {
        path.push_str(&format!("&duration={}", duration_ms / 1_000));
    }

    match http_get(&path) {
        Http::Ok(body) => match serde_json::from_slice::<LrcLibTrack>(&body) {
            Ok(track) => Outcome::Track(track),
            Err(_) => Outcome::Miss,
        },
        Http::Status(404) => Outcome::Miss,
        Http::Status(_) => Outcome::Miss,
        Http::Failed => Outcome::Failed,
    }
}

fn api_search(candidate: &Candidate, duration_ms: u64) -> Outcome {
    let path = format!(
        "/api/search?q={}",
        encode(&format!("{} {}", candidate.artist, candidate.title)),
    );

    match http_get(&path) {
        Http::Ok(body) => {
            let Ok(tracks) = serde_json::from_slice::<Vec<LrcLibTrack>>(&body) else {
                return Outcome::Miss;
            };
            let best = tracks
                .into_iter()
                .filter(|track| {
                    track
                        .synced_lyrics
                        .as_deref()
                        .map(|lyrics| !lyrics.trim().is_empty())
                        .unwrap_or(false)
                })
                .min_by_key(|track| duration_distance(track.duration, duration_ms));
            match best {
                Some(track) => Outcome::Track(track),
                None => Outcome::Miss,
            }
        }
        Http::Status(404) => Outcome::Miss,
        Http::Status(_) => Outcome::Miss,
        Http::Failed => Outcome::Failed,
    }
}

/// Sort key in whole milliseconds; `0` when either side has no duration, so a
/// duration-less result still wins over nothing.
fn duration_distance(duration_s: Option<f64>, duration_ms: u64) -> u64 {
    match (duration_s, duration_ms) {
        (Some(seconds), ms) if ms > 0 => ((seconds * 1_000.0) - ms as f64).abs().round() as u64,
        _ => 0,
    }
}

/* ── title cleanup ── */

/// YouTube titles carry the marketing wrapper, LRCLIB does not:
/// "Shape of You (Official Music Video)" is stored as "Shape of You".
const NOISE: [&str; 22] = [
    "official video",
    "official music video",
    "official audio",
    "official lyric",
    "music video",
    "lyric video",
    "lyrics video",
    "with lyrics",
    "lyrics",
    "lyric",
    "visualizer",
    "visualiser",
    "audio",
    "explicit",
    "color coded",
    "colour coded",
    "remaster",
    "remastered",
    "4k",
    "8k",
    "hd",
    "m/v",
];

fn is_noise(value: &str) -> bool {
    let lower = value.to_lowercase();
    NOISE.iter().any(|noise| lower.contains(noise))
}

/// Everything the uploader wrapped around the song, minus the wrapper: bracketed
/// noise groups, trailing "- Official Video" segments, and the "|" separators
/// YouTube creators use like hyphens.
fn clean_title(raw: &str) -> String {
    let normalized = raw.replace(['\u{2013}', '\u{2014}'], "-");
    let unwrapped = strip_brackets(&normalized, is_noise);
    let mut kept = split_segments(&unwrapped);

    while kept.len() > 1 && is_noise(kept.last().map(String::as_str).unwrap_or("")) {
        kept.pop();
    }
    tidy(&kept.join(" - "))
}

fn split_segments(text: &str) -> Vec<String> {
    // `|` is a separator in YouTube titles but punctuation inside a real one,
    // so it only splits when surrounded by spaces.
    let normalized = text.replace(" | ", " - ");
    normalized
        .split(" - ")
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

fn strip_brackets(text: &str, drop: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut inner = String::new();

    for ch in text.chars() {
        match ch {
            '(' | '[' | '{' => {
                if depth == 0 {
                    inner.clear();
                } else {
                    inner.push(ch);
                }
                depth += 1;
            }
            ')' | ']' | '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    if !drop(&inner) {
                        out.push(match ch {
                            ')' => '(',
                            ']' => '[',
                            _ => '{',
                        });
                        out.push_str(&inner);
                        out.push(ch);
                    }
                } else {
                    inner.push(ch);
                }
            }
            _ if depth > 0 => inner.push(ch),
            _ => out.push(ch),
        }
    }

    // An unbalanced opener is literal text, not a wrapper.
    if depth > 0 {
        out.push(' ');
        out.push_str(&inner);
    }
    out
}

fn tidy(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .trim_matches(|ch: char| {
            ch.is_whitespace() || matches!(ch, '-' | '|' | ':' | ',' | '"' | '~')
        })
        .to_string()
}

fn strip_topic(artist: &str) -> String {
    let trimmed = artist.trim();
    // Auto-generated YouTube artist channels are named "Artist - Topic".
    trimmed
        .strip_suffix(" - Topic")
        .unwrap_or(trimmed)
        .to_string()
}

/// Ordered guesses, best first. Most YouTube sessions report the artist
/// correctly; the rest put "Artist - Song" in the title with the channel in
/// the artist field, so the split covers both shapes.
fn candidates(query: &TrackQuery) -> Vec<Candidate> {
    let artist = tidy(&strip_topic(&query.artist));
    let title = clean_title(&query.title);
    let mut out: Vec<Candidate> = Vec::new();

    let mut push = |title: String, artist: String| {
        let title = tidy(&title);
        let artist = tidy(&artist);
        if title.is_empty() || artist.is_empty() {
            return;
        }
        let duplicate = out.iter().any(|candidate| {
            candidate.title.eq_ignore_ascii_case(&title)
                && candidate.artist.eq_ignore_ascii_case(&artist)
        });
        if !duplicate {
            out.push(Candidate { title, artist });
        }
    };

    let normalized = query.title.replace(['\u{2013}', '\u{2014}'], "-");
    let segments: Vec<String> = split_segments(&strip_brackets(&normalized, is_noise))
        .into_iter()
        .filter(|segment| !is_noise(segment))
        .collect();

    // "Artist - Song" is the dominant YouTube shape, and the raw title almost
    // never exists in a lyrics database, so the split is tried first.
    if segments.len() >= 2 {
        let last = clean_title(&segments[segments.len() - 1]);
        let previous = clean_title(&segments[segments.len() - 2]);
        push(last.clone(), previous);
        if segments.len() >= 3 {
            // "Channel - Artist - Song"
            push(last.clone(), clean_title(&segments[0]));
        }
        push(last, artist.clone());
    }

    push(title, artist);
    out
}

/* ── LRC ── */

fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let mut offset_ms: i64 = 0;
    let mut timed: Vec<(i64, String)> = Vec::new();

    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps: Vec<i64> = Vec::new();

        // A line may carry several stamps: `[00:12.00][01:12.00] text`.
        while let Some(after) = rest.strip_prefix('[') {
            let Some(close) = after.find(']') else { break };
            let inner = &after[..close];
            rest = after[close + 1..].trim_start();

            if let Some(value) = inner.strip_prefix("offset:") {
                if let Ok(parsed) = value.trim().parse::<i64>() {
                    offset_ms = parsed;
                }
                continue;
            }
            if let Some(at) = parse_stamp(inner) {
                stamps.push(at);
            }
        }

        let line = strip_word_tags(rest).trim().to_string();
        if line.is_empty() {
            continue;
        }
        for at in stamps {
            timed.push((at, line.clone()));
        }
    }

    let mut lines: Vec<LyricLine> = timed
        .into_iter()
        .map(|(at, text)| LyricLine {
            // A positive offset shifts the lyrics earlier, per LRC convention.
            at_ms: (at - offset_ms).max(0) as u64,
            text,
        })
        .collect();
    lines.sort_by_key(|line| line.at_ms);
    lines.dedup_by(|a, b| a.at_ms == b.at_ms && a.text == b.text);
    lines
}

/// `mm:ss`, `mm:ss.xx`, `mm:ss.xxx`.
fn parse_stamp(inner: &str) -> Option<i64> {
    let (minutes, rest) = inner.trim().split_once(':')?;
    let minutes: i64 = minutes.trim().parse().ok()?;

    let (seconds, fraction) = match rest.split_once('.') {
        Some((seconds, fraction)) => (seconds, Some(fraction)),
        None => (rest, None),
    };
    let seconds: i64 = seconds.trim().parse().ok()?;

    let millis = match fraction {
        Some(fraction) => {
            let digits: String = fraction
                .chars()
                .take_while(|ch| ch.is_ascii_digit())
                .collect();
            if digits.is_empty() {
                0
            } else {
                let mut padded = digits;
                padded.truncate(3);
                while padded.len() < 3 {
                    padded.push('0');
                }
                padded.parse::<i64>().ok()?
            }
        }
        None => 0,
    };

    Some((minutes * 60 + seconds) * 1_000 + millis)
}

/// Enhanced LRC embeds `<00:12.34>` word timings inside the line; render the
/// words, keep the line's own stamp.
fn strip_word_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for ch in text.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out
}

/* ── HTTP (WinHTTP) ── */

enum Http {
    Ok(Vec<u8>),
    Status(u32),
    Failed,
}

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(raw: *mut core::ffi::c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn http_get(path: &str) -> Http {
    unsafe {
        let agent = HSTRING::from("Miro/0.1.0 (Windows)");
        let Some(session) = Handle::new(WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )) else {
            return Http::Failed;
        };

        // Never let a captive portal or a dead route hang the worker for long.
        let _ = WinHttpSetTimeouts(session.0, 4_000, 4_000, 4_000, 8_000);

        let host = HSTRING::from(HOST);
        let Some(connect) = Handle::new(WinHttpConnect(
            session.0,
            &host,
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        )) else {
            return Http::Failed;
        };

        let verb = HSTRING::from("GET");
        let target = HSTRING::from(path);
        let Some(request) = Handle::new(WinHttpOpenRequest(
            connect.0,
            &verb,
            &target,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )) else {
            return Http::Failed;
        };

        let headers: Vec<u16> = "Accept: application/json\r\n".encode_utf16().collect();
        if WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0).is_err() {
            return Http::Failed;
        }
        if WinHttpReceiveResponse(request.0, std::ptr::null_mut()).is_err() {
            return Http::Failed;
        }

        let mut status = 0u32;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let status_ok = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .is_ok();

        let mut body: Vec<u8> = Vec::new();
        loop {
            let mut available = 0u32;
            if WinHttpQueryDataAvailable(request.0, &mut available).is_err() {
                return Http::Failed;
            }
            if available == 0 {
                break;
            }
            let mut chunk = vec![0u8; available as usize];
            let mut read = 0u32;
            if WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), available, &mut read).is_err()
            {
                return Http::Failed;
            }
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
            if body.len() > MAX_BODY_BYTES {
                return Http::Failed;
            }
        }

        if status_ok && status == 200 {
            Http::Ok(body)
        } else if status_ok {
            Http::Status(status)
        } else {
            // Header query failed but the body arrived; let the JSON parser decide.
            Http::Ok(body)
        }
    }
}

/// Percent-encode a query component. Byte-wise over UTF-8, so non-ASCII titles
/// survive intact.
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synced_lrc() {
        let lrc = "[ar:Ed Sheeran]\n[ti:Shape of You]\n\
                   [00:00.00] The club isn't the best place\n\
                   [00:07.12] So the bar is where I go\n\
                   [00:14.36][00:21.00] Come on now, follow my lead";
        let lines = parse_lrc(lrc);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].at_ms, 0);
        assert_eq!(lines[1].at_ms, 7_120);
        assert!(lines[1].text.starts_with("So the bar"));
        assert_eq!(lines[2].at_ms, 14_360);
        assert_eq!(lines[3].at_ms, 21_000);
    }

    #[test]
    fn applies_offset_and_sorts() {
        let lrc = "[offset:+500]\n[00:10.00]second\n[00:05.00]first";
        let lines = parse_lrc(lrc);
        assert_eq!(lines[0].text, "first");
        assert_eq!(lines[0].at_ms, 4_500);
        assert_eq!(lines[1].at_ms, 9_500);
    }

    #[test]
    fn keeps_words_of_enhanced_lrc() {
        let lrc = "[00:01.00]<00:01.00>Hello <00:01.50>world";
        let lines = parse_lrc(lrc);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Hello world");
    }

    #[test]
    fn strips_youtube_wrapping() {
        assert_eq!(
            clean_title("Shape of You (Official Music Video)"),
            "Shape of You"
        );
        assert_eq!(
            clean_title("Blinding Lights [Official Audio] - Remastered"),
            "Blinding Lights"
        );
        assert_eq!(
            clean_title("Levitating (feat. DaBaby)"),
            "Levitating (feat. DaBaby)"
        );
        assert_eq!(clean_title("Some Song | Lyrics"), "Some Song");
    }

    #[test]
    fn splits_artist_and_song_from_title() {
        let query = TrackQuery {
            key: String::from("k"),
            title: String::from("Ed Sheeran - Shape of You (Official Video)"),
            artist: String::from("Ed Sheeran - Topic"),
            duration_ms: 233_000,
        };
        let found = candidates(&query);
        assert_eq!(found[0].artist, "Ed Sheeran");
        assert_eq!(found[0].title, "Shape of You");
        assert!(
            found
                .iter()
                .any(|candidate| candidate.title == "Shape of You"
                    && candidate.artist == "Ed Sheeran")
        );
    }

    #[test]
    fn encodes_query_components() {
        assert_eq!(encode("Shape of You"), "Shape%20of%20You");
        assert_eq!(encode("Beyoncé"), "Beyonc%C3%A9");
        assert_eq!(encode("a&b=c"), "a%26b%3Dc");
    }

    /// Live LRCLIB round-trip through WinHTTP. Network-dependent, so opt-in:
    /// `cargo test --lib -- --ignored --nocapture lyrics`.
    #[test]
    #[ignore]
    fn fetches_synced_lyrics_from_lrclib() {
        let query = TrackQuery {
            key: String::from("test"),
            title: String::from("Ed Sheeran - Shape of You (Official Music Video)"),
            artist: String::from("Ed Sheeran"),
            duration_ms: 233_000,
        };
        let state = fetch(&query);
        eprintln!(
            "[lyrics] status={} lines={}",
            state.status,
            state.lines.len()
        );
        for line in state.lines.iter().take(3) {
            eprintln!("[lyrics]   {:>7} ms  {}", line.at_ms, line.text);
        }
        assert_eq!(state.status, "ready");
        assert!(state.lines.len() > 10);
        assert!(
            state
                .lines
                .windows(2)
                .all(|pair| pair[0].at_ms <= pair[1].at_ms)
        );
    }
}
