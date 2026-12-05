//! Bringing a reporter's own files into the memory (Imports.cs, `shared/spec/data.md` section 14):
//! documents, spreadsheets, email, web pages, pictures and recordings. Nothing is sent anywhere;
//! reading happens on this computer.
//!
//! What has no text layer (pictures, scanned PDF pages, recordings) goes through a [`Readers`]
//! implementation supplied by the app: [`Tesseract`] (when installed) for pictures and scanned
//! pages, and the models module for speech, using [`transcribe`] for the conversion and timing.
//!
//! PDF text comes from the pure-Rust `pdf-extract` crate (decision "Linux" in
//! `shared/spec/decisions.md`): text can differ slightly from PdfPig on Windows.

use crate::desk::Desk;
use crate::text::{self, re};
use crate::{Cancel, Error, Result};
use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const TEXT: [&str; 11] = [".txt", ".md", ".markdown", ".log", ".json", ".xml", ".csv", ".tsv", ".rtf", ".srt", ".vtt"];
pub const PAGES: [&str; 4] = [".html", ".htm", ".xhtml", ".mht"];
pub const OFFICE: [&str; 5] = [".pdf", ".docx", ".xlsx", ".pptx", ".odt"];
pub const MAIL: [&str; 1] = [".eml"];
pub const PICTURES: [&str; 9] = [".png", ".jpg", ".jpeg", ".tif", ".tiff", ".bmp", ".gif", ".webp", ".heic"];
pub const SOUND: [&str; 13] = [".wav", ".mp3", ".m4a", ".wma", ".aac", ".flac", ".ogg", ".mp4", ".mov", ".m4v", ".wmv", ".avi", ".mkv"];

const MAX_TEXT: usize = 3_000_000;
const MAX_FILE: u64 = 2 << 30;

/// Every supported extension, in picker order.
pub fn supported() -> Vec<&'static str> {
    TEXT.iter().chain(&PAGES).chain(&OFFICE).chain(&MAIL).chain(&PICTURES).chain(&SOUND).copied().collect()
}

// ---- Readers ----------------------------------------------------------------------------

/// Ways of reading what has no text layer, supplied by the app (C# `Readers`). Each pair is
/// "can it" and "do it"; the defaults say no.
pub trait Readers {
    /// Whether pictures can be read (text recognition is available).
    fn reads_pictures(&self) -> bool {
        false
    }
    /// Text recognised in a picture file, lines joined with `\n`.
    fn picture(&self, path: &Path, cancel: &Cancel) -> Result<String> {
        let _ = (path, cancel);
        Err(Error::InvalidOperation("Text recognition is not available.".into()))
    }
    /// Whether scanned PDF pages can be read.
    fn reads_pdf_pages(&self) -> bool {
        false
    }
    /// Text recognised on page `index` (from 0) of a PDF; `""` when there is no such page.
    fn pdf_page(&self, path: &Path, index: usize, cancel: &Cancel) -> Result<String> {
        let _ = (path, index, cancel);
        Err(Error::InvalidOperation("Text recognition is not available.".into()))
    }
    /// Whether recordings can be transcribed.
    fn hears_speech(&self) -> bool {
        false
    }
    /// A transcript of the speech in an audio or video file (see [`transcribe`]).
    fn speech(&self, path: &Path, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<String> {
        let _ = (path, progress, cancel);
        Err(Error::InvalidOperation("Transcribing needs a model that hears audio. Choose one on the Models page.".into()))
    }
}

/// No text recognition and no speech.
pub struct NoReaders;
impl Readers for NoReaders {}

fn on_path(program: &str, arg: &str) -> bool {
    Command::new(program).arg(arg).output().map(|o| o.status.success()).unwrap_or(false)
}

/// Text recognition with the `tesseract` command, and scanned PDF pages rendered with poppler's
/// `pdftoppm` (both optional system packages: `tesseract-ocr`, `poppler-utils`).
#[derive(Clone, Debug)]
pub struct Tesseract {
    pdftoppm: bool,
    /// Tesseract languages, e.g. `eng` or `eng+deu`; empty for tesseract's default.
    pub languages: String,
}

impl Tesseract {
    /// The reader, when `tesseract` is installed.
    pub fn find() -> Option<Tesseract> {
        on_path("tesseract", "--version").then(|| Tesseract { pdftoppm: on_path("pdftoppm", "-v"), languages: String::new() })
    }

    fn recognize(&self, image: &Path, cancel: &Cancel) -> Result<String> {
        cancel.check()?;
        let mut cmd = Command::new("tesseract");
        cmd.arg(image).arg("stdout");
        if !self.languages.is_empty() {
            cmd.arg("-l").arg(&self.languages);
        }
        let out = cmd.output()?;
        cancel.check()?;
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(Error::InvalidData(format!("Text recognition could not read this picture ({why}).")));
        }
        let text_ = String::from_utf8_lossy(&out.stdout);
        Ok(text_.lines().map(|l| l.trim_end_matches(['\u{c}', ' ', '\r'])).filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("\n"))
    }
}

impl Readers for Tesseract {
    fn reads_pictures(&self) -> bool {
        true
    }
    fn picture(&self, path: &Path, cancel: &Cancel) -> Result<String> {
        self.recognize(path, cancel)
    }
    fn reads_pdf_pages(&self) -> bool {
        self.pdftoppm
    }
    fn pdf_page(&self, path: &Path, index: usize, cancel: &Cancel) -> Result<String> {
        let dir = std::env::temp_dir().join(format!("rsn-{}", crate::guid_n()));
        std::fs::create_dir_all(&dir)?;
        let result = (|| -> Result<String> {
            let page = (index + 1).to_string();
            // 202 dpi is 2.8 pixels per point, as Windows renders scanned pages.
            let out = Command::new("pdftoppm").args(["-f", &page, "-l", &page, "-r", "202", "-png"]).arg(path).arg(dir.join("page")).output()?;
            cancel.check()?;
            let image = std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
            match image {
                Some(image) => self.recognize(&image, cancel),
                None if out.status.success() || out.status.code() == Some(99) => Ok(String::new()),
                None => Err(Error::InvalidData(format!("The page could not be rendered ({}).", String::from_utf8_lossy(&out.stderr).trim()))),
            }
        })();
        let _ = std::fs::remove_dir_all(&dir);
        result
    }
}

/// Text recognition from [`Tesseract`] (when installed) plus speech from the models module.
pub struct LinuxReaders {
    pub ocr: Option<Tesseract>,
    /// `(path, progress, cancel) -> transcript`, usually built on [`transcribe`].
    pub speech: Option<Box<dyn Fn(&Path, &dyn Fn(&str), &Cancel) -> Result<String> + Send + Sync>>,
}

impl LinuxReaders {
    /// Tesseract when installed; no speech until the models module supplies it.
    pub fn new() -> LinuxReaders {
        LinuxReaders { ocr: Tesseract::find(), speech: None }
    }
}

impl Default for LinuxReaders {
    fn default() -> Self {
        LinuxReaders::new()
    }
}

impl Readers for LinuxReaders {
    fn reads_pictures(&self) -> bool {
        self.ocr.is_some()
    }
    fn picture(&self, path: &Path, cancel: &Cancel) -> Result<String> {
        match &self.ocr {
            Some(t) => t.picture(path, cancel),
            None => NoReaders.picture(path, cancel),
        }
    }
    fn reads_pdf_pages(&self) -> bool {
        self.ocr.as_ref().is_some_and(|t| t.reads_pdf_pages())
    }
    fn pdf_page(&self, path: &Path, index: usize, cancel: &Cancel) -> Result<String> {
        match &self.ocr {
            Some(t) => t.pdf_page(path, index, cancel),
            None => NoReaders.pdf_page(path, index, cancel),
        }
    }
    fn hears_speech(&self) -> bool {
        self.speech.is_some()
    }
    fn speech(&self, path: &Path, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<String> {
        match &self.speech {
            Some(s) => s(path, progress, cancel),
            None => NoReaders.speech(path, progress, cancel),
        }
    }
}

// ---- Speech (conversion and pieces; the model is the caller's) ------------------------------

/// Transcribes a recording the way Windows does: converts it to 16 kHz mono 16-bit PCM with
/// `ffmpeg`, cuts it into 30-second pieces, skips near-silence (RMS < 120), and sends each piece
/// as a standalone WAV to `describe` (the model's `Describe("audio/wav", bytes)`), writing
/// `[mm:ss] text` lines (CRLF). `ready` runs after conversion, before the first piece.
pub fn transcribe(
    path: &Path,
    ready: &mut dyn FnMut(&dyn Fn(&str), &Cancel) -> Result<()>,
    describe: &mut dyn FnMut(&[u8], &Cancel) -> Result<String>,
    progress: &dyn Fn(&str),
    cancel: &Cancel,
) -> Result<String> {
    let wav = std::env::temp_dir().join(format!("rsn-{}.wav", crate::guid_n()));
    let result = (|| -> Result<String> {
        progress("Converting the recording");
        let out = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-i"])
            .arg(path)
            .args(["-vn", "-ac", "1", "-ar", "16000", "-acodec", "pcm_s16le", "-f", "wav"])
            .arg(&wav)
            .output();
        let out = match out {
            Ok(o) => o,
            Err(e) => return Err(Error::InvalidData(format!("This computer cannot read the sound in this file (ffmpeg is not available: {e})."))),
        };
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr).trim().lines().last().unwrap_or("").to_string();
            return Err(Error::InvalidData(format!("This computer cannot read the sound in this file ({why}).")));
        }
        cancel.check()?;
        let pcm = samples(&std::fs::read(&wav)?)?;
        const SECOND: usize = 16000 * 2;
        const PIECE: usize = 30 * SECOND;
        ready(progress, cancel)?;
        let mut text_ = String::new();
        let pieces = pcm.len().div_ceil(PIECE);
        for i in 0..pieces {
            cancel.check()?;
            progress(&format!("Transcribing {} of {}", i + 1, pieces));
            let start = i * PIECE;
            let chunk = &pcm[start..(start + PIECE).min(pcm.len())];
            // Skip near-silence rather than asking the model to imagine words.
            if loudness(chunk) < 120.0 {
                continue;
            }
            let said = describe(&wave(chunk), cancel)?;
            let seconds = i * 30;
            text_.push_str(&format!("[{:02}:{:02}] {}\r\n", seconds / 60, seconds % 60, said.trim()));
        }
        Ok(text_)
    })();
    let _ = std::fs::remove_file(&wav);
    result
}

/// The `data` chunk of a WAV file.
pub fn samples(wav: &[u8]) -> Result<Vec<u8>> {
    let mut at = 12usize;
    while at + 8 <= wav.len() {
        let id = &wav[at..at + 4];
        let size = i32::from_le_bytes([wav[at + 4], wav[at + 5], wav[at + 6], wav[at + 7]]);
        if id == b"data" {
            let n = (size.max(0) as usize).min(wav.len() - at - 8);
            return Ok(wav[at + 8..at + 8 + n].to_vec());
        }
        if size < 0 {
            break;
        }
        at += 8 + size as usize + (size as usize & 1);
    }
    Err(Error::InvalidData("The converted recording has no sound data.".into()))
}

/// Root mean square of 16-bit samples, sampling one every 64 bytes.
pub fn loudness(pcm: &[u8]) -> f64 {
    let mut sum = 0.0;
    let mut n = 0;
    let mut i = 0;
    while i + 1 < pcm.len() {
        let s = i16::from_le_bytes([pcm[i], pcm[i + 1]]) as f64;
        sum += s * s;
        n += 1;
        i += 64;
    }
    if n == 0 { 0.0 } else { (sum / n as f64).sqrt() }
}

/// A standalone WAV (PCM 16 kHz mono 16-bit) around raw samples.
pub fn wave(pcm: &[u8]) -> Vec<u8> {
    let mut w = Vec::with_capacity(44 + pcm.len());
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + pcm.len() as i32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16i32.to_le_bytes());
    w.extend_from_slice(&1i16.to_le_bytes());
    w.extend_from_slice(&1i16.to_le_bytes());
    w.extend_from_slice(&16000i32.to_le_bytes());
    w.extend_from_slice(&32000i32.to_le_bytes());
    w.extend_from_slice(&2i16.to_le_bytes());
    w.extend_from_slice(&16i16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(pcm.len() as i32).to_le_bytes());
    w.extend_from_slice(pcm);
    w
}

// ---- Paths ------------------------------------------------------------------------------

/// `Path.GetExtension`: from the last `.` of the file name (with the dot), or `""`.
pub fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rfind('.') {
        Some(i) if i + 1 < name.len() => name[i..].to_string(),
        _ => String::new(),
    }
}

/// `Path.GetFileNameWithoutExtension`.
pub fn name_without_extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rfind('.') {
        Some(i) => name[..i].to_string(),
        None => name.to_string(),
    }
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

fn hidden(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes().first() == Some(&b'.')
}

/// Every supported file in the given files and folders, folders searched throughout (at most
/// 5000 per folder; dot-files and dot-folders skipped). Files named directly are kept whatever
/// their type. Duplicates (ignoring case) are dropped.
pub fn expand(paths: &[PathBuf]) -> Vec<PathBuf> {
    let supported = supported();
    let mut files = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut found = Vec::new();
            let mut queue = std::collections::VecDeque::from([p.clone()]);
            'walk: while let Some(d) = queue.pop_front() {
                let Ok(entries) = std::fs::read_dir(&d) else { continue };
                for e in entries.flatten() {
                    if hidden(&e.file_name()) {
                        continue;
                    }
                    let path = e.path();
                    let Ok(meta) = std::fs::metadata(&path) else { continue };
                    if meta.is_dir() {
                        queue.push_back(path);
                    } else {
                        let ext = extension(&path.to_string_lossy());
                        if supported.iter().any(|s| s.eq_ignore_ascii_case(&ext)) {
                            found.push(path);
                            if found.len() == 5000 {
                                break 'walk;
                            }
                        }
                    }
                }
            }
            files.extend(found);
        } else if p.is_file() {
            files.push(p.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    files.retain(|f| seen.insert(text::upper(&f.to_string_lossy())));
    files
}

// ---- Bringing in ----------------------------------------------------------------------------

/// What became of one file brought in.
#[derive(Clone, Debug, PartialEq)]
pub struct Brought {
    pub path: String,
    /// The source id: the new article, or the one already holding these bytes; 0 when left out.
    pub source: i64,
    pub note: String,
    pub added: bool,
}

impl Brought {
    fn new(path: &str, source: i64, note: &str, added: bool) -> Brought {
        Brought { path: path.into(), source, note: note.into(), added }
    }
}

/// Brings files and folders into the memory. Each file is fingerprinted (SHA-256), so the same
/// bytes are never brought in twice. Reports `Bringing in {i} of {n}: {name}`.
pub fn bring(desk: &Desk, paths: &[PathBuf], confidential: bool, readers: &dyn Readers, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<Vec<Brought>> {
    let files = expand(paths);
    let mut results = Vec::new();
    for (i, file) in files.iter().enumerate() {
        cancel.check()?;
        let path = file.to_string_lossy().into_owned();
        progress(&format!("Bringing in {} of {}: {}", i + 1, files.len(), file_name(&path)));
        let one = (|| -> Result<Brought> {
            let info = std::fs::metadata(file)?;
            if info.len() > MAX_FILE {
                return Ok(Brought::new(&path, 0, "Larger than 2 GB; left out.", false));
            }
            let sha = crate::sha256_file(file, cancel)?;
            let known = desk.source_with_fingerprint(&sha)?;
            if known > 0 {
                return Ok(Brought::new(&path, known, "Already in the newsroom.", false));
            }
            let (title, body, date, note) = read(file, readers, progress, cancel)?;
            let body = if text::len16(&body) > MAX_TEXT { text::left16(&body, MAX_TEXT) } else { body };
            if text::len16(body.trim()) < 20 {
                return Ok(Brought::new(&path, 0, if note.is_empty() { "No readable text found." } else { &note }, false));
            }
            let date0 = if date.is_empty() { crate::iso(info.modified()?.into()) } else { date };
            let title = if title.trim().is_empty() { name_without_extension(&path) } else { title.trim().to_string() };
            let kept = desk.keep_file(&title, file, &body, &date0)?;
            desk.set_origin(kept.id, &path, &sha, confidential)?;
            Ok(Brought::new(&path, kept.id, &note, true))
        })();
        match one {
            Ok(b) => results.push(b),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => results.push(Brought::new(&path, 0, &e.to_string(), false)),
        }
    }
    Ok(results)
}

/// The title, text, date and any note for one file.
pub fn read(path: &Path, readers: &dyn Readers, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<(String, String, String, String)> {
    let p = path.to_string_lossy().into_owned();
    let ext = text::lower(&extension(&p));
    let name = name_without_extension(&p);
    let ext = ext.as_str();
    if TEXT.contains(&ext) {
        let mut t = decode_text(&std::fs::read(path)?);
        if ext == ".rtf" {
            t = rtf(&t);
        }
        if ext == ".srt" || ext == ".vtt" {
            t = re!(r"(?m)^(\d+|WEBVTT.*|[\d:.,]+ --> [\d:.,]+.*)\r?$").replace_all(&t, "").into_owned();
        }
        return Ok((name, t, String::new(), String::new()));
    }
    if PAGES.contains(&ext) {
        let html = decode_text(&std::fs::read(path)?);
        let title = re!(r"(?is)<title[^>]*>(.*?)</title>").captures(&html).map(|c| text::html_decode(&c[1]).trim().to_string());
        let mut body = text::readable(&html);
        if text::len16(&body) < 200 {
            body = text::plain(&text::remove_blocks(&html, re!(r"(?i)<(script|style)\b[^>]*>"), " "));
        }
        return Ok((title.unwrap_or(name), body, String::new(), String::new()));
    }
    match ext {
        ".pdf" => return pdf(path, readers, progress, cancel),
        ".docx" => return docx(path),
        ".odt" => return odt(path),
        ".xlsx" => return Ok((name, xlsx(path)?, String::new(), String::new())),
        ".pptx" => return Ok((name, pptx(path)?, String::new(), String::new())),
        ".eml" => return Ok(email(&latin1(&std::fs::read(path)?), &name)),
        _ => {}
    }
    if PICTURES.contains(&ext) {
        if !readers.reads_pictures() {
            return Ok((name, String::new(), String::new(), "Text recognition is not available.".into()));
        }
        let t = readers.picture(path, cancel)?;
        let note = if text::len16(t.trim()) < 20 { "No legible text in this picture." } else { "Text read by Tesseract text recognition; check it against the picture." };
        return Ok((name, t, String::new(), note.into()));
    }
    if SOUND.contains(&ext) {
        if !readers.hears_speech() {
            return Ok((name, String::new(), String::new(), "Transcribing needs a model that hears audio. Choose one on the Models page.".into()));
        }
        let t = readers.speech(path, progress, cancel)?;
        return Ok((name, t, String::new(), "Transcript made by the local model; check quotes against the recording.".into()));
    }
    Ok((name, String::new(), String::new(), "This kind of file is not supported.".into()))
}

// ---- Text decoding ----------------------------------------------------------------------

/// `File.ReadAllText`: a byte-order mark chooses UTF-8, UTF-16 or UTF-32 (and is removed);
/// otherwise UTF-8. Invalid bytes become U+FFFD.
pub fn decode_text(bytes: &[u8]) -> String {
    fn utf32(b: &[u8], big: bool) -> String {
        b.chunks(4)
            .map(|c| {
                if c.len() < 4 {
                    return '\u{FFFD}';
                }
                let v = if big { u32::from_be_bytes([c[0], c[1], c[2], c[3]]) } else { u32::from_le_bytes([c[0], c[1], c[2], c[3]]) };
                char::from_u32(v).unwrap_or('\u{FFFD}')
            })
            .collect()
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return encoding_rs::UTF_16BE.decode_without_bom_handling(&bytes[2..]).0.into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        if bytes.len() >= 4 && bytes[2] == 0 && bytes[3] == 0 {
            return utf32(&bytes[4..], false);
        }
        return encoding_rs::UTF_16LE.decode_without_bom_handling(&bytes[2..]).0.into_owned();
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.starts_with(&[0, 0, 0xFE, 0xFF]) {
        return utf32(&bytes[4..], true);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

fn latin1_bytes(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

/// `Encoding.GetEncoding(charset).GetString(bytes)`, UTF-8 when the charset is unknown.
fn decode(bytes: &[u8], charset: &str) -> String {
    let label = charset.trim().to_ascii_lowercase();
    match label.as_str() {
        "iso-8859-1" | "iso_8859-1" | "latin1" | "l1" | "ibm819" | "cp819" | "iso-ir-100" | "csisolatin1" | "iso8859-1" => return latin1(bytes),
        "us-ascii" | "ascii" | "ansi_x3.4-1968" | "iso646-us" | "us" | "cp367" | "ibm367" | "csascii" => {
            return bytes.iter().map(|&b| if b < 0x80 { b as char } else { '?' }).collect();
        }
        "utf-32" | "utf-32le" => return decode_utf32_plain(bytes, false),
        "utf-32be" => return decode_utf32_plain(bytes, true),
        _ => {}
    }
    match encoding_rs::Encoding::for_label(label.as_bytes()) {
        Some(e) if e != encoding_rs::REPLACEMENT => e.decode_without_bom_handling(bytes).0.into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn decode_utf32_plain(bytes: &[u8], big: bool) -> String {
    let mut with = if big { vec![0, 0, 0xFE, 0xFF] } else { vec![0xFF, 0xFE, 0, 0] };
    with.extend_from_slice(bytes);
    decode_text(&with)
}

// ---- PDF --------------------------------------------------------------------------------

fn pdf_string(o: &pdf_extract::Object) -> Option<String> {
    let bytes = match o {
        pdf_extract::Object::String(b, _) => b,
        _ => return None,
    };
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return Some(encoding_rs::UTF_16BE.decode_without_bom_handling(&bytes[2..]).0.into_owned());
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Some(String::from_utf8_lossy(&bytes[3..]).into_owned());
    }
    Some(latin1(bytes))
}

/// A PDF date (`D:YYYYMMDDHHmmSS+HH'mm'`) in UTC, ISO "O".
fn pdf_date(s: &str) -> Option<String> {
    let s = s.trim().strip_prefix("D:").unwrap_or(s.trim());
    let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 4 {
        return None;
    }
    let num = |from: usize, len: usize, default: u32| digits.get(from..from + len).and_then(|d| d.parse().ok()).unwrap_or(default);
    let date = chrono::NaiveDate::from_ymd_opt(num(0, 4, 0) as i32, num(4, 2, 1), num(6, 2, 1))?;
    let time = date.and_hms_opt(num(8, 2, 0), num(10, 2, 0), num(12, 2, 0))?;
    let rest = &s[digits.len()..];
    let mut offset = 0i64;
    if let Some(sign) = rest.chars().next().filter(|c| *c == '+' || *c == '-') {
        let zone: String = rest[1..].chars().filter(char::is_ascii_digit).collect();
        let h: i64 = zone.get(0..2).and_then(|d| d.parse().ok()).unwrap_or(0);
        let m: i64 = zone.get(2..4).and_then(|d| d.parse().ok()).unwrap_or(0);
        offset = (h * 60 + m) * if sign == '-' { -1 } else { 1 };
    }
    let utc = time - chrono::Duration::minutes(offset);
    Some(crate::iso(chrono::DateTime::from_naive_utc_and_offset(utc, chrono::Utc)))
}

fn pdf(path: &Path, readers: &dyn Readers, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<(String, String, String, String)> {
    let name = name_without_extension(&path.to_string_lossy());
    let bytes = std::fs::read(path)?;
    let doc = pdf_extract::Document::load_mem(&bytes).map_err(|e| Error::InvalidData(format!("This PDF could not be read ({e}).")))?;
    let count = doc.get_pages().len();
    let mut title = name.clone();
    let mut date = String::new();
    let info = doc.trailer.get(b"Info").ok().and_then(|o| match o {
        pdf_extract::Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    });
    if let Some(pdf_extract::Object::Dictionary(info)) = info {
        if let Some(t) = info.get(b"Title").ok().and_then(pdf_string) {
            if text::len16(&t) > 3 && !text::contains_ignore_case(&t, "Microsoft Word") {
                title = t.trim().to_string();
            }
        }
        if let Some(d) = info.get(b"CreationDate").ok().and_then(pdf_string).and_then(|d| pdf_date(&d)) {
            date = d;
        }
    }
    cancel.check()?;
    let extracted = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem_by_pages(&bytes));
    let mut pages: Vec<String> = match extracted {
        Ok(Ok(pages)) => pages,
        Ok(Err(e)) => return Err(Error::InvalidData(format!("The text of this PDF could not be read ({e})."))),
        Err(_) => return Err(Error::InvalidData("The text of this PDF could not be read.".into())),
    };
    pages.resize(pages.len().max(count), String::new());
    // Pages with no text layer are scans: read them with text recognition.
    let mut scanned = 0;
    for i in 0..pages.len() {
        if text::len16(pages[i].trim()) < 25 && readers.reads_pdf_pages() {
            progress(&format!("Reading scanned page {} of {} of {}", i + 1, count, name));
            pages[i] = readers.pdf_page(path, i, cancel)?;
            scanned += 1;
        }
    }
    let body = pages.iter().enumerate().map(|(i, p)| format!("[Page {}]\n{}", i + 1, p.trim())).collect::<Vec<_>>().join("\n\n");
    let note = if scanned == 0 {
        String::new()
    } else {
        format!("{scanned} scanned page{} read by text recognition; check quotes against the original.", if scanned == 1 { "" } else { "s" })
    };
    Ok((title, body, date, note))
}

// ---- Office files ----------------------------------------------------------------------

/// An XML element tree as `XDocument.Load` sees it: whitespace-only text is dropped unless
/// `xml:space="preserve"` applies.
#[derive(Debug)]
struct XNode {
    ns: String,
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<XChild>,
}

#[derive(Debug)]
enum XChild {
    Element(XNode),
    Text(String),
}

impl XNode {
    fn build(n: roxmltree::Node, preserve: bool) -> XNode {
        let preserve = match n.attribute(("http://www.w3.org/XML/1998/namespace", "space")) {
            Some("preserve") => true,
            Some("default") => false,
            _ => preserve,
        };
        let mut children = Vec::new();
        for c in n.children() {
            if c.is_element() {
                children.push(XChild::Element(XNode::build(c, preserve)));
            } else if c.is_text() {
                let t = c.text().unwrap_or("");
                if preserve || !t.chars().all(|ch| matches!(ch, ' ' | '\t' | '\r' | '\n')) {
                    match children.last_mut() {
                        Some(XChild::Text(prev)) => prev.push_str(t),
                        _ => children.push(XChild::Text(t.to_string())),
                    }
                }
            }
        }
        XNode {
            ns: n.tag_name().namespace().unwrap_or("").to_string(),
            name: n.tag_name().name().to_string(),
            attrs: n.attributes().filter(|a| a.namespace().is_none()).map(|a| (a.name().to_string(), a.value().to_string())).collect(),
            children,
        }
    }

    fn is(&self, ns: &str, name: &str) -> bool {
        self.ns == ns && self.name == name
    }

    fn attribute(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn elements(&self) -> impl Iterator<Item = &XNode> {
        self.children.iter().filter_map(|c| match c {
            XChild::Element(e) => Some(e),
            _ => None,
        })
    }

    /// Every descendant element (not this one), in document order.
    fn descendants(&self) -> Vec<&XNode> {
        let mut out = Vec::new();
        fn walk<'a>(n: &'a XNode, out: &mut Vec<&'a XNode>) {
            for e in n.elements() {
                out.push(e);
                walk(e, out);
            }
        }
        walk(self, &mut out);
        out
    }

    /// `XElement.Value`: all descendant text.
    fn value(&self) -> String {
        let mut s = String::new();
        fn walk(n: &XNode, s: &mut String) {
            for c in &n.children {
                match c {
                    XChild::Text(t) => s.push_str(t),
                    XChild::Element(e) => walk(e, s),
                }
            }
        }
        walk(self, &mut s);
        s
    }
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>> {
    Ok(zip::ZipArchive::new(std::fs::File::open(path)?)?)
}

fn entry_names(zip: &mut zip::ZipArchive<std::fs::File>) -> Vec<String> {
    (0..zip.len()).filter_map(|i| zip.by_index_raw(i).ok().map(|e| e.name().to_string())).collect()
}

/// One XML part of a zip, as its root element; `None` when the part is missing.
fn part(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Result<Option<XNode>> {
    let mut entry = match zip.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes)?;
    let xml = decode_text(&bytes);
    let doc = roxmltree::Document::parse(&xml).map_err(|e| Error::InvalidData(e.to_string()))?;
    Ok(Some(XNode::build(doc.root_element(), false)))
}

/// The root as a node list for `XDocument.Descendants()`: the root and everything under it.
fn all<'a>(root: &'a XNode) -> Vec<&'a XNode> {
    let mut v = vec![root];
    v.extend(root.descendants());
    v
}

fn words(e: &XNode, ns: &str) -> String {
    e.descendants().into_iter().filter(|d| d.is(ns, "t")).map(|d| d.value()).collect()
}

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

fn docx(path: &Path) -> Result<(String, String, String, String)> {
    let mut zip = open_zip(path)?;
    let doc = part(&mut zip, "word/document.xml")?.ok_or_else(|| Error::InvalidData("This Word file has no document.".into()))?;
    let paragraphs: Vec<String> = all(&doc).into_iter().filter(|e| e.is(W, "p")).map(|p| words(p, W)).filter(|t| !t.trim().is_empty()).collect();
    let core = part(&mut zip, "docProps/core.xml")?;
    let first = |local: &str| core.as_ref().and_then(|c| all(c).into_iter().find(|e| e.name == local).map(|e| e.value())).unwrap_or_default();
    let title = first("title");
    let created = first("created");
    let title = if text::len16(&title) > 3 { title } else { name_without_extension(&path.to_string_lossy()) };
    Ok((title, paragraphs.join("\n"), created, String::new()))
}

fn odt(path: &Path) -> Result<(String, String, String, String)> {
    let mut zip = open_zip(path)?;
    let doc = part(&mut zip, "content.xml")?.ok_or_else(|| Error::InvalidData("This document has no content.".into()))?;
    let paragraphs: Vec<String> = all(&doc).into_iter().filter(|e| e.name == "p" || e.name == "h").map(|e| e.value()).filter(|t| !t.trim().is_empty()).collect();
    Ok((name_without_extension(&path.to_string_lossy()), paragraphs.join("\n"), String::new(), String::new()))
}

/// Entries matching `pattern`, ordered by their first number (stable).
fn numbered(names: &[String], pattern: &regex::Regex) -> Vec<String> {
    let mut found: Vec<(u64, String)> = names
        .iter()
        .filter(|n| pattern.is_match(n))
        .map(|n| (re!(r"\d+").find(n).and_then(|m| m.as_str().parse().ok()).unwrap_or(u64::MAX), n.clone()))
        .collect();
    found.sort_by_key(|(k, _)| *k);
    found.into_iter().map(|(_, n)| n).collect()
}

fn xlsx(path: &Path) -> Result<String> {
    let mut zip = open_zip(path)?;
    let shared: Vec<String> = part(&mut zip, "xl/sharedStrings.xml")?.map(|r| r.elements().filter(|e| e.is(S, "si")).map(|si| words(si, S)).collect()).unwrap_or_default();
    let names: Vec<String> = part(&mut zip, "xl/workbook.xml")?
        .map(|w| all(&w).into_iter().filter(|e| e.is(S, "sheet")).map(|e| e.attribute("name").unwrap_or("Sheet").to_string()).collect())
        .unwrap_or_default();
    let sheets = numbered(&entry_names(&mut zip), re!(r"^xl/worksheets/sheet\d+\.xml$"));
    let mut output = String::new();
    let mut rows = 0;
    for (n, sheet_name) in sheets.iter().enumerate() {
        if rows >= 50_000 {
            break;
        }
        let label = names.get(n).cloned().unwrap_or_else(|| format!("Sheet {}", n + 1));
        output.push_str(&format!("[Sheet: {label}]\r\n"));
        let Some(sheet) = part(&mut zip, sheet_name)? else { continue };
        for row in all(&sheet).into_iter().filter(|e| e.is(S, "row")) {
            let mut cells = Vec::new();
            for c in row.elements().filter(|e| e.is(S, "c")) {
                let kind = c.attribute("t");
                let v = c.elements().find(|e| e.is(S, "v")).map(|e| e.value()).unwrap_or_default();
                let cell = if kind == Some("s") && v.trim().parse::<i64>().is_ok() {
                    let i = v.trim().parse::<i64>().unwrap_or(0);
                    if i < 0 {
                        return Err(Error::Other("Index was out of range. Must be non-negative and less than the size of the collection. (Parameter 'index')".into()));
                    }
                    if (i as usize) < shared.len() { shared[i as usize].clone() } else { v }
                } else if kind == Some("inlineStr") {
                    words(c, S)
                } else {
                    v
                };
                cells.push(cell);
            }
            let line = cells.join("\t");
            if !line.trim().is_empty() {
                output.push_str(&line);
                output.push_str("\r\n");
                rows += 1;
            }
        }
    }
    Ok(output)
}

fn pptx(path: &Path) -> Result<String> {
    let mut zip = open_zip(path)?;
    let slides = numbered(&entry_names(&mut zip), re!(r"^ppt/slides/slide\d+\.xml$"));
    let mut output = String::new();
    for (k, slide) in slides.iter().enumerate() {
        let doc = part(&mut zip, slide)?;
        output.push_str(&format!("[Slide {}]\r\n", k + 1));
        if let Some(doc) = doc {
            for p in all(&doc).into_iter().filter(|e| e.is(A, "p")) {
                let t = words(p, A);
                if !t.trim().is_empty() {
                    output.push_str(&t);
                    output.push_str("\r\n");
                }
            }
        }
    }
    Ok(output)
}

/// Plain text from RTF, roughly: paragraph marks to new lines, hex escapes (Latin-1) decoded,
/// control words and groups removed.
pub fn rtf(rtf_: &str) -> String {
    let t = re!(r"\\par[d]?").replace_all(rtf_, "\n");
    let t = re!(r"\\'([0-9a-f]{2})").replace_all(&t, |c: &regex::Captures| (u8::from_str_radix(&c[1], 16).unwrap_or(b'?') as char).to_string());
    re!(r"\{\\\*[^{}]*\}|\\[a-z]+-?\d* ?|[{}]").replace_all(&t, "").into_owned()
}

// ---- Email ----------------------------------------------------------------------------------

/// Reads a saved email (text as Latin-1): who wrote to whom and when, then the readable body.
/// Returns (title, body, date, note).
pub fn email(raw: &str, fallback: &str) -> (String, String, String, String) {
    let (headers, body) = split_headers(raw);
    let h = |name: &str| header_words(headers.get(&text::lower(name)).map(String::as_str).unwrap_or(""));
    let text_ = mail_body(&headers, &body);
    let date_header = re!(r"\s*\(.*\)\s*$").replace(&h("Date"), "").into_owned();
    let date = email_date(&date_header).unwrap_or_default();
    let cc = h("Cc");
    let head = format!(
        "From: {}\nTo: {}\n{}Date: {}\nSubject: {}\n\n",
        h("From"),
        h("To"),
        if cc.is_empty() { String::new() } else { format!("Cc: {cc}\n") },
        h("Date"),
        h("Subject")
    );
    let subject = h("Subject");
    (if subject.is_empty() { fallback.to_string() } else { subject }, head + text_.trim(), date, String::new())
}

fn email_date(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let t = chrono::DateTime::parse_from_rfc2822(s).or_else(|_| chrono::DateTime::parse_from_rfc3339(s)).ok()?;
    Some(crate::iso(t.with_timezone(&chrono::Utc)))
}

fn split_headers(raw: &str) -> (HashMap<String, String>, String) {
    let raw = raw.replace("\r\n", "\n");
    let (head, body) = match raw.find("\n\n") {
        Some(i) => (&raw[..i], raw[i + 2..].to_string()),
        None => (raw.as_str(), String::new()),
    };
    let mut map: HashMap<String, String> = HashMap::new();
    let mut last: Option<String> = None;
    for line in head.split('\n') {
        let first_space = line.chars().next().is_some_and(char::is_whitespace);
        if first_space && last.is_some() {
            let key = last.clone().unwrap_or_default();
            let v = map.entry(key).or_default();
            v.push(' ');
            v.push_str(line.trim());
        } else if let Some(colon) = line.find(':').filter(|&c| c > 0) {
            let name = text::lower(line[..colon].trim());
            map.insert(name.clone(), line[colon + 1..].trim().to_string());
            last = Some(name);
        }
    }
    (map, body)
}

fn starts_ignore_case(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix))
}

fn mail_body(headers: &HashMap<String, String>, body: &str) -> String {
    let ty = headers.get("content-type").cloned().unwrap_or_else(|| "text/plain".into());
    let boundary = re!(r#"(?i)boundary="?([^";]+)"?"#).captures(&ty).map(|c| c[1].to_string());
    if let (true, Some(boundary)) = (starts_ignore_case(&ty, "multipart/"), boundary) {
        let parts: Vec<(HashMap<String, String>, String)> = body
            .split(&format!("--{boundary}"))
            .map(|p| p.trim_start_matches('\n'))
            .filter(|p| !p.is_empty() && !p.starts_with("--"))
            .map(split_headers)
            .collect();
        let get = |h: &HashMap<String, String>, k: &str, d: &str| h.get(k).cloned().unwrap_or_else(|| d.to_string());
        let plain = parts.iter().find(|(h, _)| starts_ignore_case(&get(h, "content-type", "text/plain"), "text/plain") && !h.contains_key("content-disposition"));
        let html = parts.iter().find(|(h, _)| starts_ignore_case(&get(h, "content-type", ""), "text/html"));
        let nested = parts.iter().find(|(h, _)| starts_ignore_case(&get(h, "content-type", ""), "multipart/"));
        let attachments: Vec<String> = parts
            .iter()
            .filter_map(|(h, _)| {
                let s = format!("{} {}", get(h, "content-disposition", ""), get(h, "content-type", ""));
                re!(r#"(?i)(?:file)?name\*?="?([^";]+)"?"#).captures(&s).map(|c| header_words(&c[1]))
            })
            .collect();
        let main = match plain.or(nested).or(html) {
            Some((h, b)) => mail_body(h, b),
            None => String::new(),
        };
        return if attachments.is_empty() { main } else { format!("{main}\n\nAttachments: {}", attachments.join(", ")) };
    }
    let encoding = text::lower(headers.get("content-transfer-encoding").map(String::as_str).unwrap_or(""));
    let charset = re!(r#"(?i)charset="?([\w-]+)"#).captures(&ty).map(|c| c[1].to_string()).unwrap_or_else(|| "utf-8".into());
    let bytes = match encoding.as_str() {
        "base64" => try_base64(body),
        "quoted-printable" => quoted_printable(body),
        _ => latin1_bytes(body),
    };
    let t = decode(&bytes, &charset);
    if starts_ignore_case(&ty, "text/html") { text::plain(&re!(r"(?i)<(br|p|div|tr)\b[^>]*>").replace_all(&t, "\n")) } else { t }
}

fn try_base64(s: &str) -> Vec<u8> {
    use base64::Engine;
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
    const ENGINE: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true).with_decode_padding_mode(DecodePaddingMode::RequireCanonical),
    );
    let compact = re!(r"\s").replace_all(s, "");
    ENGINE.decode(compact.as_bytes()).unwrap_or_else(|_| latin1_bytes(s))
}

fn quoted_printable(s: &str) -> Vec<u8> {
    let s = re!("=\r?\n").replace_all(s, "");
    let chars: Vec<char> = s.chars().collect();
    let mut bytes = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '=' && i + 2 < chars.len() && chars[i + 1].is_ascii_hexdigit() && chars[i + 2].is_ascii_hexdigit() {
            let hex: String = chars[i + 1..i + 3].iter().collect();
            bytes.push(u8::from_str_radix(&hex, 16).unwrap_or(0));
            i += 3;
        } else {
            bytes.push(chars[i] as u32 as u8);
            i += 1;
        }
    }
    bytes
}

/// Decodes header words like `=?utf-8?B?...?=` and `=?iso-8859-1?Q?...?=`.
fn header_words(header: &str) -> String {
    re!(r"=\?([\w-]+)\?([BbQq])\?([^?]*)\?=\s*")
        .replace_all(header, |c: &regex::Captures| {
            let data = if c[2].eq_ignore_ascii_case("B") { try_base64(&c[3]) } else { quoted_printable(&c[3].replace('_', " ")) };
            decode(&data, &c[1])
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_fixture() {
        let raw = "From: Source <source@example.org>\r\nTo: Desk <desk@example.org>\r\nSubject: =?UTF-8?Q?Harbor_contract_=E2=80=94_minutes?=\r\nDate: Tue, 3 Mar 2020 10:00:00 +0000\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nThe board minutes from June show the vote on the dredging contract was 4=\r\n to 3.\r\n";
        let (title, body, date, _) = email(raw, "tip");
        assert_eq!(title, "Harbor contract — minutes");
        assert!(body.contains("4 to 3"));
        assert_eq!(date, "2020-03-03T10:00:00.0000000Z");
    }

    #[test]
    fn paths() {
        assert_eq!(extension("/a/b.TXT"), ".TXT");
        assert_eq!(extension("/a/.txt"), ".txt");
        assert_eq!(extension("/a/b."), "");
        assert_eq!(name_without_extension("/a/b.c.txt"), "b.c");
    }

    #[test]
    fn rtf_text() {
        assert_eq!(rtf(r"{\rtf1\ansi Caf\'e9\par next}"), "Café\n next");
    }
}
