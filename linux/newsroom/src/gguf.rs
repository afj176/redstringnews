//! GGUF headers and models on disk (Gguf.cs, `shared/spec/models.md` section 3).
//!
//! Only the key/value header is read; tensor data is never touched. Results are cached per
//! `path|last-write ticks`, null results included, as on Windows.

use crate::text::{self, re};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

/// Header facts read from a GGUF file (C# record `Gguf`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Gguf {
    pub architecture: String,
    pub name: String,
    pub size_label: String,
    pub context_length: i64,
    pub layers: i64,
    pub embedding: i64,
    pub heads: i64,
    pub kv_heads: i64,
    pub has_pooling: bool,
    pub has_chat_template: bool,
    /// `audiocpp.model_spec.family` ("" when missing).
    pub family: String,
    /// `tokenizer.ggml.model` ("" when missing, `updates.md` 2.2).
    pub tokenizer: String,
    /// `tokenizer.ggml.pre` ("" when missing).
    pub pretokenizer: String,
}

impl Gguf {
    /// An audio.cpp package (any task: speech, voices, music).
    pub fn is_audio(&self) -> bool {
        self.architecture == "audiocpp"
    }

    /// An audio.cpp package that turns speech into text (`models.md` 2.7).
    pub fn is_speech(&self) -> bool {
        self.is_audio() && crate::speech::FAMILIES.contains(&self.family.as_str())
    }

    /// An embedding model: it declares a pooling type, or it is a BERT-style architecture.
    pub fn is_embedding(&self) -> bool {
        self.has_pooling || text::contains_ignore_case(&self.architecture, "bert")
    }

    /// Approximate bytes used by a 16-bit KV cache at the given context.
    pub fn kv_bytes(&self, context: i64) -> i64 {
        if self.layers <= 0 || self.embedding <= 0 || self.heads <= 0 {
            return 0;
        }
        let kv = if self.kv_heads > 0 { self.kv_heads } else { self.heads };
        4i64.wrapping_mul(self.layers).wrapping_mul(context).wrapping_mul(self.embedding / self.heads).wrapping_mul(kv)
    }
}

/// .NET `[A-Za-z0-9]` (ASCII letters and digits).
fn alnum(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// .NET `\d`: any Unicode decimal digit.
fn digit(c: char) -> bool {
    c.is_ascii_digit() || (!c.is_ascii() && re!(r"^\d$").is_match(c.encode_utf8(&mut [0; 4])))
}

/// .NET `[A-Z0-9_]` with `RegexOptions.IgnoreCase`.
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn at_ci(chars: &[char], p: usize, literal: &str) -> bool {
    let lit: Vec<char> = literal.chars().collect();
    p + lit.len() <= chars.len() && chars[p..p + lit.len()].iter().zip(&lit).all(|(a, b)| a.to_ascii_uppercase() == *b)
}

/// The quantization in a file name (`Gguf.Quant`): the first match of
/// `(?<![A-Za-z0-9])(UD-)?(I?Q\d[A-Z0-9_]*|BF16|F16|F32|MXFP4[A-Z0-9_]*)(?=[-.]|$)` (ignore
/// case), upper-cased; "" when there is none. The `regex` crate has no look-around, so the
/// backtracking .NET does is written out.
pub fn quant(file: &str) -> String {
    let chars: Vec<char> = file.chars().collect();
    let n = chars.len();
    let ahead = |e: usize| e == n || chars[e] == '-' || chars[e] == '.';
    // A greedy `[A-Z0-9_]*` from q, giving back characters until the look-ahead holds.
    let star = |q: usize| -> Option<usize> {
        let mut max = q;
        while max < n && word(chars[max]) {
            max += 1;
        }
        (q..=max).rev().find(|&e| ahead(e))
    };
    let body = |p: usize| -> Option<usize> {
        for with_i in [true, false] {
            let mut q = p;
            if with_i {
                if !at_ci(&chars, q, "I") {
                    continue;
                }
                q += 1;
            }
            if at_ci(&chars, q, "Q") && q + 1 < n && digit(chars[q + 1]) {
                if let Some(e) = star(q + 2) {
                    return Some(e);
                }
            }
        }
        for lit in ["BF16", "F16", "F32"] {
            if at_ci(&chars, p, lit) && ahead(p + lit.len()) {
                return Some(p + lit.len());
            }
        }
        if at_ci(&chars, p, "MXFP4") {
            if let Some(e) = star(p + 5) {
                return Some(e);
            }
        }
        None
    };
    for start in 0..n {
        if start > 0 && alnum(chars[start - 1]) {
            continue;
        }
        for ud in [true, false] {
            let mut p = start;
            if ud {
                if !at_ci(&chars, p, "UD-") {
                    continue;
                }
                p += 3;
            }
            if let Some(e) = body(p) {
                return text::upper(&chars[start..e].iter().collect::<String>());
            }
        }
    }
    String::new()
}

static CACHE: LazyLock<Mutex<HashMap<String, Option<Gguf>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// .NET ticks (100 ns since 0001-01-01 UTC) of a file's last write.
pub fn write_ticks(path: &Path) -> std::io::Result<i64> {
    let modified = std::fs::metadata(path)?.modified()?;
    let since = match modified.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i64 / 100,
        Err(e) => -(e.duration().as_nanos() as i64 / 100),
    };
    Ok(621_355_968_000_000_000 + since)
}

/// Reads a GGUF header (`Gguf.Read`). `None` when the file is not a readable GGUF.
pub fn read(path: &str) -> Option<Gguf> {
    let ticks = write_ticks(Path::new(path)).ok()?;
    let key = format!("{path}|{ticks}");
    if let Some(hit) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return hit.clone();
    }
    let parsed = parse(Path::new(path));
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(key, parsed.clone());
    parsed
}

struct Reader<R: Read + Seek> {
    r: R,
}

impl<R: Read + Seek> Reader<R> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut b = [0u8; N];
        self.r.read_exact(&mut b).ok()?;
        Some(b)
    }
    fn u32(&mut self) -> Option<u32> {
        self.bytes::<4>().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Option<u64> {
        self.bytes::<8>().map(u64::from_le_bytes)
    }
    fn string(&mut self) -> Option<String> {
        let length = self.u64()?;
        if length > 16 * 1024 * 1024 {
            return None;
        }
        let mut b = vec![0u8; length as usize];
        self.r.read_exact(&mut b).ok()?;
        Some(String::from_utf8_lossy(&b).into_owned())
    }
    fn skip_string(&mut self) -> Option<()> {
        let length = self.u64()?;
        if length > 16 * 1024 * 1024 {
            return None;
        }
        let copied = std::io::copy(&mut (&mut self.r).take(length), &mut std::io::sink()).ok()?;
        (copied == length).then_some(())
    }
    fn number(&mut self, kind: u32) -> Option<i64> {
        Some(match kind {
            0 | 7 => self.bytes::<1>()?[0] as i64,
            1 => self.bytes::<1>()?[0] as i8 as i64,
            2 => u16::from_le_bytes(self.bytes()?) as i64,
            3 => i16::from_le_bytes(self.bytes()?) as i64,
            4 => self.u32()? as i64,
            5 => i32::from_le_bytes(self.bytes()?) as i64,
            6 => dotnet_long(f32::from_le_bytes(self.bytes()?) as f64),
            10 => self.u64()? as i64,
            11 => i64::from_le_bytes(self.bytes()?),
            12 => dotnet_long(f64::from_le_bytes(self.bytes()?)),
            _ => return None,
        })
    }
    fn skip_array(&mut self) -> Option<()> {
        let kind = self.u32()?;
        let count = self.u64()?;
        let width: u64 = match kind {
            0 | 1 | 7 => 1,
            2 | 3 => 2,
            4..=6 => 4,
            10..=12 => 8,
            _ => 0,
        };
        if width > 0 {
            let bytes = count.checked_mul(width).filter(|b| *b <= i64::MAX as u64)?;
            // .NET seeks past the end without complaint; the next read then hits the end.
            self.r.seek(SeekFrom::Current(bytes as i64)).ok()?;
            return Some(());
        }
        if kind != 8 {
            return if count == 0 { Some(()) } else { None };
        }
        for _ in 0..count {
            self.skip_string()?;
        }
        Some(())
    }
}

/// `(long)double` in .NET: truncation toward zero; out-of-range values saturate on x64/arm64.
fn dotnet_long(v: f64) -> i64 {
    v as i64
}

fn parse(path: &Path) -> Option<Gguf> {
    let file = std::fs::File::open(path).ok()?;
    let mut r = Reader { r: std::io::BufReader::with_capacity(1 << 16, file) };
    if r.u32()? != 0x4655_4747 || r.u32()? < 2 {
        return None;
    }
    r.u64()?;
    let count = r.u64()?;
    if count > 100_000 {
        return None;
    }
    let mut text_: HashMap<String, String> = HashMap::new();
    let mut number: HashMap<String, i64> = HashMap::new();
    for _ in 0..count {
        let key = r.string()?;
        let kind = r.u32()?;
        match kind {
            8 => {
                let v = r.string()?;
                text_.insert(key, v);
            }
            9 => r.skip_array()?,
            _ => {
                let v = r.number(kind)?;
                number.insert(key, v);
            }
        }
    }
    let arch = text_.get("general.architecture").cloned().unwrap_or_default();
    let n = |k: &str| number.get(&format!("{arch}.{k}")).copied().unwrap_or(0);
    Some(Gguf {
        name: text_.get("general.name").cloned().unwrap_or_default(),
        size_label: text_.get("general.size_label").cloned().unwrap_or_default(),
        context_length: n("context_length"),
        layers: n("block_count"),
        embedding: n("embedding_length"),
        heads: n("attention.head_count"),
        kv_heads: n("attention.head_count_kv"),
        has_pooling: number.contains_key(&format!("{arch}.pooling_type")),
        has_chat_template: text_.contains_key("tokenizer.chat_template"),
        family: text_.get("audiocpp.model_spec.family").cloned().unwrap_or_default(),
        tokenizer: text_.get("tokenizer.ggml.model").cloned().unwrap_or_default(),
        pretokenizer: text_.get("tokenizer.ggml.pre").cloned().unwrap_or_default(),
        architecture: arch,
    })
}

/// The architecture and tokenizer from the start of a GGUF, for weights that are not downloaded
/// yet (`Gguf.Peek(bytes)`, `updates.md` 2.4). Keys past the end of the bytes read as "". `None`
/// when fewer than 24 bytes or the magic is wrong.
pub fn peek(bytes: &[u8]) -> Option<crate::support::Header> {
    if bytes.len() < 24 || u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) != 0x4655_4747 {
        return None;
    }
    let mut r = Reader { r: std::io::Cursor::new(&bytes[4..]) };
    let mut text_: HashMap<String, String> = HashMap::new();
    // Stops quietly where the bytes run out, keeping what was read.
    let _ = (|| -> Option<()> {
        r.u32()?;
        r.u64()?;
        let count = r.u64()?;
        let mut i = 0u64;
        while i < count && i < 100_000 {
            let key = r.string()?;
            let kind = r.u32()?;
            match kind {
                8 => {
                    let v = r.string()?;
                    text_.insert(key, v);
                }
                9 => r.skip_array()?,
                _ => {
                    r.number(kind)?;
                }
            }
            if text_.contains_key("tokenizer.ggml.pre") {
                break;
            }
            i += 1;
        }
        Some(())
    })();
    let get = |k: &str| text_.get(k).cloned().unwrap_or_default();
    Some(crate::support::Header { architecture: get("general.architecture"), tokenizer: get("tokenizer.ggml.model"), pretokenizer: get("tokenizer.ggml.pre") })
}

const PEEK_BYTES: usize = 8 * 1024 * 1024;

/// Peeks at weights online (`Gguf.Peek(url)`): the first 8 MiB by a range request, 30 s.
pub fn peek_url(url: &str, cancel: &crate::Cancel) -> crate::Result<Option<crate::support::Header>> {
    let url = url.to_string();
    let bytes = crate::models::cancellable(cancel, move || {
        let reply = crate::models::web()?
            .get(&url)
            .header("Range", format!("bytes=0-{}", PEEK_BYTES - 1))
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .map_err(crate::models::http_error)?;
        let mut reply = crate::models::success(reply)?;
        let mut buffer = Vec::with_capacity(1 << 20);
        let mut chunk = vec![0u8; 1 << 16];
        while buffer.len() < PEEK_BYTES {
            let n = reply.read(&mut chunk).map_err(|e| crate::Error::http(e.to_string()))?;
            if n == 0 {
                break;
            }
            let take = n.min(PEEK_BYTES - buffer.len());
            buffer.extend_from_slice(&chunk[..take]);
        }
        Ok(buffer)
    })?;
    Ok(peek(&bytes))
}

/// A GGUF on disk, with split shards folded into one entry (C# record `LocalModel`).
#[derive(Clone, Debug, PartialEq)]
pub struct LocalModel {
    pub path: String,
    pub title: String,
    pub publisher: String,
    pub origin: String,
    pub quant: String,
    pub bytes: i64,
    pub managed: bool,
    pub info: Option<Gguf>,
    pub projectors: Vec<String>,
    /// The place it was found in ("" for imported files).
    pub place: String,
}

impl LocalModel {
    pub fn is_embedding(&self) -> bool {
        self.info.as_ref().is_some_and(Gguf::is_embedding)
    }

    pub fn is_speech(&self) -> bool {
        self.info.as_ref().is_some_and(Gguf::is_speech)
    }

    /// The file name without its extension or a trailing `-00001-of-00003`.
    pub fn clean(path: &str) -> String {
        let name = crate::imports::name_without_extension(path);
        re!(r"-\d{5}-of-\d{5}$").replace(&name, "").into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quants() {
        assert_eq!(quant("Qwen3-8B-UD-Q4_K_XL"), "UD-Q4_K_XL");
        assert_eq!(quant("gemma-BF16"), "BF16");
        assert_eq!(quant("Inkling-2-Mini-IQ4_NL"), "IQ4_NL");
        assert_eq!(quant("Qwen3-8B-Q5_K_M"), "Q5_K_M");
        assert_eq!(quant("x-UD-Q4_K_XL.gguf"), "UD-Q4_K_XL");
        assert_eq!(quant("mmproj-F16.gguf"), "F16");
        assert_eq!(quant("gpt-oss-20b-MXFP4.gguf"), "MXFP4");
        assert_eq!(quant("model-q8_0"), "Q8_0");
        assert_eq!(quant("AQ4_K"), "");
        assert_eq!(quant("plain"), "");
    }

    #[test]
    fn clean() {
        assert_eq!(LocalModel::clean("/m/Qwen3-32B-Q4_K_M-00001-of-00002.gguf"), "Qwen3-32B-Q4_K_M");
        assert_eq!(LocalModel::clean("/m/a.b.gguf"), "a.b");
    }

    #[test]
    fn header() {
        let mut b: Vec<u8> = Vec::new();
        let s = |b: &mut Vec<u8>, t: &str| {
            b.extend((t.len() as u64).to_le_bytes());
            b.extend(t.as_bytes());
        };
        b.extend(0x4655_4747u32.to_le_bytes());
        b.extend(3u32.to_le_bytes());
        b.extend(0u64.to_le_bytes());
        b.extend(4u64.to_le_bytes());
        s(&mut b, "general.architecture");
        b.extend(8u32.to_le_bytes());
        s(&mut b, "llama");
        s(&mut b, "llama.block_count");
        b.extend(4u32.to_le_bytes());
        b.extend(32u32.to_le_bytes());
        s(&mut b, "tokenizer.ggml.tokens");
        b.extend(9u32.to_le_bytes());
        b.extend(8u32.to_le_bytes());
        b.extend(2u64.to_le_bytes());
        s(&mut b, "a");
        s(&mut b, "bc");
        s(&mut b, "llama.rope.freq_base");
        b.extend(6u32.to_le_bytes());
        b.extend(10000.7f32.to_le_bytes());
        let p = std::env::temp_dir().join(format!("rsn-gguf-{}.gguf", crate::guid_n()));
        std::fs::write(&p, &b).unwrap();
        let g = read(p.to_str().unwrap()).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!(g.architecture, "llama");
        assert_eq!(g.layers, 32);
        assert!(!g.has_chat_template && !g.is_embedding());
    }
}
