using System.Collections.Concurrent;
using System.Text;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>Header facts read from a GGUF file. Tensor data is never touched.</summary>
public sealed record Gguf(
    string Architecture,
    string Name,
    string SizeLabel,
    long ContextLength,
    long Layers,
    long Embedding,
    long Heads,
    long KvHeads,
    bool HasPooling,
    bool HasChatTemplate,
    string Family = "",
    string Tokenizer = "",
    string Pretokenizer = ""
)
{
    static readonly ConcurrentDictionary<string, Gguf?> cache = new();

    public bool IsEmbedding =>
        HasPooling || Architecture.Contains("bert", StringComparison.OrdinalIgnoreCase);

    /// <summary>An audio.cpp package (any task: speech, voices, music).</summary>
    public bool IsAudio => Architecture == "audiocpp";

    /// <summary>An audio.cpp package that turns speech into text.</summary>
    public bool IsSpeech => IsAudio && Speech.Families.Contains(Family);

    /// <summary>Approximate bytes used by a 16-bit KV cache at the given context.</summary>
    public long KvBytes(long context)
    {
        if (Layers <= 0 || Embedding <= 0 || Heads <= 0)
            return 0;
        var kv = KvHeads > 0 ? KvHeads : Heads;
        return 2 * 2 * Layers * context * (Embedding / Heads) * kv;
    }

    public static string Quant(string file)
    {
        var m = Regex.Match(
            file,
            @"(?<![A-Za-z0-9])(UD-)?(I?Q\d[A-Z0-9_]*|BF16|F16|F32|MXFP4[A-Z0-9_]*)(?=[-.]|$)",
            RegexOptions.IgnoreCase
        );
        return m.Success ? m.Value.ToUpperInvariant() : "";
    }

    public static Gguf? Read(string path)
    {
        try
        {
            var key = path + "|" + File.GetLastWriteTimeUtc(path).Ticks;
            return cache.GetOrAdd(key, _ => Parse(path));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    static Gguf? Parse(string path)
    {
        try
        {
            using var file = new FileStream(
                path,
                FileMode.Open,
                FileAccess.Read,
                FileShare.ReadWrite | FileShare.Delete,
                1 << 16
            );
            using var r = new BinaryReader(file);
            if (r.ReadUInt32() != 0x46554747 || r.ReadUInt32() < 2)
                return null;
            r.ReadUInt64();
            var count = r.ReadUInt64();
            if (count > 100_000)
                return null;
            var text = new Dictionary<string, string>();
            var number = new Dictionary<string, long>();
            for (ulong i = 0; i < count; i++)
            {
                var key = ReadString(r);
                var type = r.ReadUInt32();
                switch (type)
                {
                    case 8:
                        text[key] = ReadString(r);
                        break;
                    case 9:
                        SkipArray(r);
                        break;
                    default:
                        number[key] = ReadNumber(r, type);
                        break;
                }
            }
            var arch = text.GetValueOrDefault("general.architecture", "");
            long N(string k) => number.GetValueOrDefault(arch + "." + k);
            return new(
                arch,
                text.GetValueOrDefault("general.name", ""),
                text.GetValueOrDefault("general.size_label", ""),
                N("context_length"),
                N("block_count"),
                N("embedding_length"),
                N("attention.head_count"),
                N("attention.head_count_kv"),
                number.ContainsKey(arch + ".pooling_type"),
                text.ContainsKey("tokenizer.chat_template"),
                text.GetValueOrDefault("audiocpp.model_spec.family", ""),
                text.GetValueOrDefault("tokenizer.ggml.model", ""),
                text.GetValueOrDefault("tokenizer.ggml.pre", "")
            );
        }
        catch (Exception e)
            when (e
                    is IOException
                        or UnauthorizedAccessException
                        or InvalidDataException
                        or OverflowException
            )
        {
            return null;
        }
    }

    /// <summary>
    /// The architecture and tokenizer from the start of a GGUF, for weights that are not downloaded
    /// yet (updates.md 2.4). Keys past the end of the bytes read as "". Null when fewer than 24
    /// bytes or the magic is wrong.
    /// </summary>
    public static Header? Peek(byte[] bytes)
    {
        if (bytes.Length < 24)
            return null;
        using var r = new BinaryReader(new MemoryStream(bytes, false));
        if (r.ReadUInt32() != 0x46554747)
            return null;
        var text = new Dictionary<string, string>();
        try
        {
            r.ReadUInt32();
            r.ReadUInt64();
            var count = r.ReadUInt64();
            for (ulong i = 0; i < count && i < 100_000; i++)
            {
                var key = ReadString(r, true);
                var type = r.ReadUInt32();
                if (type == 8)
                    text[key] = ReadString(r, true);
                else if (type == 9)
                    SkipArray(r);
                else
                    ReadNumber(r, type);
                if (text.ContainsKey("tokenizer.ggml.pre"))
                    break;
            }
        }
        catch (Exception e) when (e is EndOfStreamException or InvalidDataException or IOException or OverflowException) { }
        return new(
            text.GetValueOrDefault("general.architecture", ""),
            text.GetValueOrDefault("tokenizer.ggml.model", ""),
            text.GetValueOrDefault("tokenizer.ggml.pre", "")
        );
    }

    /// <summary>Peek at weights online: the first 8 MiB of the file, by a range request.</summary>
    public static async Task<Header?> Peek(string url, CancellationToken ct)
    {
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(TimeSpan.FromSeconds(30));
        using var request = new HttpRequestMessage(HttpMethod.Get, url);
        request.Headers.Range = new(0, PeekBytes - 1);
        using var reply = await Updates.Web.SendAsync(
            request,
            HttpCompletionOption.ResponseHeadersRead,
            timeout.Token
        );
        reply.EnsureSuccessStatusCode();
        await using var input = await reply.Content.ReadAsStreamAsync(timeout.Token);
        var buffer = new byte[PeekBytes];
        int total = 0;
        while (total < buffer.Length)
        {
            var n = await input.ReadAsync(buffer.AsMemory(total), timeout.Token);
            if (n == 0)
                break;
            total += n;
        }
        return Peek(buffer[..total]);
    }

    const int PeekBytes = 8 * 1024 * 1024;

    static string ReadString(BinaryReader r, bool whole)
    {
        var length = r.ReadUInt64();
        if (length > 16 * 1024 * 1024)
            throw new InvalidDataException("Unreasonable GGUF string.");
        var bytes = r.ReadBytes((int)length);
        if (whole && bytes.Length < (int)length)
            throw new EndOfStreamException();
        return Encoding.UTF8.GetString(bytes);
    }

    static string ReadString(BinaryReader r)
    {
        var length = r.ReadUInt64();
        if (length > 16 * 1024 * 1024)
            throw new InvalidDataException("Unreasonable GGUF string.");
        return Encoding.UTF8.GetString(r.ReadBytes((int)length));
    }

    static long ReadNumber(BinaryReader r, uint type) =>
        type switch
        {
            0 or 7 => r.ReadByte(),
            1 => r.ReadSByte(),
            2 => r.ReadUInt16(),
            3 => r.ReadInt16(),
            4 => r.ReadUInt32(),
            5 => r.ReadInt32(),
            6 => (long)r.ReadSingle(),
            10 => unchecked((long)r.ReadUInt64()),
            11 => r.ReadInt64(),
            12 => (long)r.ReadDouble(),
            _ => throw new InvalidDataException("Unknown GGUF value type."),
        };

    static void SkipArray(BinaryReader r)
    {
        var type = r.ReadUInt32();
        var count = r.ReadUInt64();
        int width = type switch
        {
            0 or 1 or 7 => 1,
            2 or 3 => 2,
            4 or 5 or 6 => 4,
            10 or 11 or 12 => 8,
            _ => 0,
        };
        if (width > 0)
        {
            r.BaseStream.Seek(checked((long)count * width), SeekOrigin.Current);
            return;
        }
        for (ulong i = 0; i < count; i++)
            if (type == 8)
            {
                // Tokenizer tables hold 100k+ short strings; read through the buffer, don't seek.
                var length = r.ReadUInt64();
                if (length > 16 * 1024 * 1024)
                    throw new InvalidDataException("Unreasonable GGUF string.");
                r.ReadBytes((int)length);
            }
            else
                throw new InvalidDataException("Unsupported GGUF array type.");
    }
}

/// <summary>A GGUF on disk, with split shards folded into one entry.</summary>
public sealed record LocalModel(
    string Path,
    string Title,
    string Publisher,
    string Origin,
    string Quant,
    long Bytes,
    bool Managed,
    Gguf? Info,
    string[] Projectors,
    string Place = ""
)
{
    public bool IsEmbedding => Info?.IsEmbedding == true;
    public bool IsSpeech => Info?.IsSpeech == true;

    public static string Clean(string path) =>
        Regex.Replace(System.IO.Path.GetFileNameWithoutExtension(path), @"-\d{5}-of-\d{5}$", "");
}
