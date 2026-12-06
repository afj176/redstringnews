using Newsroom;
using Windows.Graphics.Imaging;
using Windows.Media.MediaProperties;
using Windows.Media.Ocr;
using Windows.Media.Transcoding;
using Windows.Storage;
using Windows.Storage.Streams;

namespace RedString;

/// <summary>
/// The parts of bringing in files that use Windows itself: text recognition for scans and
/// photos, rendering scanned PDF pages, and converting recordings for the local model.
/// </summary>
static class WindowsReaders
{
    public static Readers For(Models models, Hearing hearing, Func<string> model, Func<string> speech) =>
        new()
        {
            Picture = Picture,
            PdfPage = PdfPage,
            Speech = (path, progress, ct) => Speech(models, hearing, model(), speech(), path, progress, ct),
        };

    static OcrEngine Engine() =>
        OcrEngine.TryCreateFromUserProfileLanguages()
        ?? OcrEngine.TryCreateFromLanguage(new Windows.Globalization.Language("en-US"))
        ?? throw new InvalidOperationException("Windows text recognition is not installed. Add an OCR language under Settings › Time & language › Language.");

    static async Task<string> Recognize(IRandomAccessStream stream, CancellationToken ct)
    {
        var decoder = await BitmapDecoder.CreateAsync(stream).AsTask(ct);
        var max = OcrEngine.MaxImageDimension;
        var transform = new BitmapTransform();
        double scale = Math.Min(1, (double)max / Math.Max(decoder.OrientedPixelWidth, decoder.OrientedPixelHeight));
        if (scale < 1)
        {
            transform.ScaledWidth = (uint)(decoder.OrientedPixelWidth * scale);
            transform.ScaledHeight = (uint)(decoder.OrientedPixelHeight * scale);
            transform.InterpolationMode = BitmapInterpolationMode.Fant;
        }
        using var bitmap = await decoder.GetSoftwareBitmapAsync(
            BitmapPixelFormat.Bgra8,
            BitmapAlphaMode.Premultiplied,
            transform,
            ExifOrientationMode.RespectExifOrientation,
            ColorManagementMode.DoNotColorManage
        ).AsTask(ct);
        var result = await Engine().RecognizeAsync(bitmap).AsTask(ct);
        return string.Join("\n", result.Lines.Select(l => l.Text));
    }

    static async Task<string> Picture(string path, CancellationToken ct)
    {
        var file = await StorageFile.GetFileFromPathAsync(path).AsTask(ct);
        using var stream = await file.OpenReadAsync().AsTask(ct);
        return await Recognize(stream, ct);
    }

    /// <summary>Renders one page of a PDF (counted from 0) and reads its text.</summary>
    static async Task<string> PdfPage(string path, int index, CancellationToken ct)
    {
        var file = await StorageFile.GetFileFromPathAsync(path).AsTask(ct);
        var document = await Windows.Data.Pdf.PdfDocument.LoadFromFileAsync(file).AsTask(ct);
        if (index >= document.PageCount)
            return "";
        using var page = document.GetPage((uint)index);
        using var stream = new InMemoryRandomAccessStream();
        var width = (uint)Math.Clamp(page.Size.Width * 2.8, 1200, OcrEngine.MaxImageDimension);
        await page.RenderToStreamAsync(stream, new Windows.Data.Pdf.PdfPageRenderOptions { DestinationWidth = width }).AsTask(ct);
        stream.Seek(0);
        return await Recognize(stream, ct);
    }

    /// <summary>
    /// Transcribes a recording (data.md 14.5): with the speech model on audio.cpp when there is
    /// one, else with the investigation model when its projector hears audio. The recording is
    /// converted to 16 kHz mono and sent in half-minute pieces, with times marked.
    /// </summary>
    static async Task<string> Speech(Models models, Hearing hearing, string model, string setting, string path, Action<string> progress, CancellationToken ct)
    {
        var hears = File.Exists(model) && models.Projector.Length > 0;
        var (route, speech) = Newsroom.Speech.Choose(setting, Models.SpeechModels(), AudioRuntimes.Current != null, hears);
        if (route == "none")
        {
            if (setting == "off")
                throw new InvalidOperationException("Recordings are turned off. Choose a speech model under Recordings on the Models page.");
            if (!File.Exists(model))
                throw new InvalidOperationException("Transcribing needs a model. Choose one on the Models page.");
            throw new InvalidOperationException("Transcribing needs a model that hears audio, with its projector. Choose one on the Models page; recordings can be brought in again afterwards.");
        }
        if (route == "audio.cpp" && !File.Exists(speech))
            throw new InvalidOperationException("The speech model for recordings is missing. Choose another under Recordings on the Models page.");
        var wav = Path.Combine(Path.GetTempPath(), $"rsn-{Guid.NewGuid():N}.wav");
        try
        {
            progress("Converting the recording");
            var source = await StorageFile.GetFileFromPathAsync(path).AsTask(ct);
            var folder = await StorageFolder.GetFolderFromPathAsync(Path.GetDirectoryName(wav)!).AsTask(ct);
            var target = await folder.CreateFileAsync(Path.GetFileName(wav), CreationCollisionOption.ReplaceExisting).AsTask(ct);
            var profile = MediaEncodingProfile.CreateWav(AudioEncodingQuality.Low);
            profile.Audio = AudioEncodingProperties.CreatePcm(16000, 1, 16);
            var prepared = await new MediaTranscoder().PrepareFileTranscodeAsync(source, target, profile).AsTask(ct);
            if (!prepared.CanTranscode)
                throw new InvalidDataException($"Windows cannot read the sound in this file ({prepared.FailureReason}).");
            await prepared.TranscodeAsync().AsTask(ct);

            var pcm = Samples(await File.ReadAllBytesAsync(wav, ct));
            const int second = 16000 * 2;
            const int piece = 30 * second;
            if (route == "audio.cpp")
                await hearing.Ready(speech, progress, ct);
            else
                await models.Ready(model, progress, ct);
            var text = new System.Text.StringBuilder();
            int pieces = (pcm.Length + piece - 1) / piece;
            for (int i = 0; i < pieces; i++)
            {
                ct.ThrowIfCancellationRequested();
                progress($"Transcribing {i + 1} of {pieces}");
                var start = i * piece;
                var chunk = pcm.AsSpan(start, Math.Min(piece, pcm.Length - start));
                // Skip near-silence rather than asking the model to imagine words.
                if (Loudness(chunk) < 120)
                    continue;
                var said = route == "audio.cpp"
                    ? await hearing.Transcribe(Wave(chunk), ct)
                    : await models.Describe("audio/wav", Wave(chunk), ct);
                var t = TimeSpan.FromSeconds(i * 30);
                text.AppendLine($"[{(int)t.TotalMinutes:00}:{t.Seconds:00}] {said.Trim()}");
            }
            return text.ToString();
        }
        finally
        {
            File.Delete(wav);
            // The speech model gives its memory back as soon as the recording is written out.
            if (route == "audio.cpp")
                hearing.Stop();
        }
    }

    static byte[] Samples(byte[] wav)
    {
        for (int at = 12; at + 8 <= wav.Length;)
        {
            var id = System.Text.Encoding.ASCII.GetString(wav, at, 4);
            var size = BitConverter.ToInt32(wav, at + 4);
            if (id == "data")
                return wav.AsSpan(at + 8, Math.Min(size, wav.Length - at - 8)).ToArray();
            at += 8 + size + (size & 1);
        }
        throw new InvalidDataException("The converted recording has no sound data.");
    }

    static double Loudness(ReadOnlySpan<byte> pcm)
    {
        double sum = 0;
        int n = 0;
        for (int i = 0; i + 1 < pcm.Length; i += 64)
        {
            short s = (short)(pcm[i] | pcm[i + 1] << 8);
            sum += s * (double)s;
            n++;
        }
        return n == 0 ? 0 : Math.Sqrt(sum / n);
    }

    static byte[] Wave(ReadOnlySpan<byte> pcm)
    {
        using var m = new MemoryStream();
        using var w = new BinaryWriter(m);
        w.Write("RIFF"u8);
        w.Write(36 + pcm.Length);
        w.Write("WAVEfmt "u8);
        w.Write(16);
        w.Write((short)1);
        w.Write((short)1);
        w.Write(16000);
        w.Write(32000);
        w.Write((short)2);
        w.Write((short)16);
        w.Write("data"u8);
        w.Write(pcm.Length);
        w.Write(pcm);
        w.Flush();
        return m.ToArray();
    }
}
