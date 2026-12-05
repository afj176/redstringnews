using System.Security.Cryptography;
using Microsoft.UI.Xaml.Controls;
using Newsroom;
using static RedString.Theme;
using Windows.Storage;
using Windows.Storage.FileProperties;
using Windows.Storage.Pickers;

namespace RedString;

public sealed partial class DeskWindow
{
    async Task<StorageFile?> Pick(params string[] extensions)
    {
        var picker = new FileOpenPicker();
        foreach (var ext in extensions)
            picker.FileTypeFilter.Add(ext);
        WinRT.Interop.InitializeWithWindow.Initialize(
            picker,
            WinRT.Interop.WindowNative.GetWindowHandle(this)
        );
        return await picker.PickSingleFileAsync();
    }

    async Task Attach(Article article, CancellationToken ct)
    {
        var file = await Pick(".png", ".jpg", ".jpeg", ".wav", ".mp4", ".mov");
        if (file == null)
            return;
        var ext = file.FileType.ToLowerInvariant();
        var directory = Path.Combine(desk.Root, "media");
        Directory.CreateDirectory(directory);
        var temp = Path.Combine(directory, Guid.NewGuid() + ".part");
        string path;
        try
        {
            using (var input = File.OpenRead(file.Path))
            await using (var output = File.Create(temp))
                await input.CopyToAsync(output, ct);
            using var data = File.OpenRead(temp);
            var hash = Convert.ToHexString(await SHA256.HashDataAsync(data, ct));
            data.Close();
            path = Path.Combine(directory, hash + ext);
            if (!File.Exists(path))
                File.Move(temp, path);
        }
        finally
        {
            File.Delete(temp);
        }
        if (!desk.Exhibits().Any(e => e.File == path && e.Source == article.Id))
            desk.Exhibit(article.Id, path, "", "");
        Report("Exhibit attached to " + article.Title);
        Draw();
    }

    async Task Analyze(Exhibit item, CancellationToken ct)
    {
        if (models.Projector.Length == 0)
            throw new InvalidOperationException(
                "This model has no vision or audio projector. Choose one on the Models page."
            );
        byte[] bytes;
        string mime;
        if (Path.GetExtension(item.File) == ".wav")
        {
            if (new FileInfo(item.File).Length > 16 * 1024 * 1024)
                throw new InvalidOperationException("Select a WAV excerpt under 16 MiB.");
            bytes = await File.ReadAllBytesAsync(item.File, ct);
            mime = "audio/wav";
        }
        else
        {
            var file = await StorageFile.GetFileFromPathAsync(item.File);
            using var thumb = await file.GetThumbnailAsync(
                ThumbnailMode.SingleItem,
                1024,
                ThumbnailOptions.ResizeThumbnail
            );
            if (thumb == null || thumb.Type != ThumbnailType.Image)
                throw new InvalidOperationException("Windows could not extract a preview image.");
            using var data = new MemoryStream();
            await thumb.AsStreamForRead().CopyToAsync(data, ct);
            bytes = data.ToArray();
            mime = thumb.ContentType;
        }
        var model = desk.Setting("model");
        await models.Ready(model, Report, ct);
        var description = await models.Describe(mime, bytes, ct);
        desk.Exhibit(item.Source, item.File, description, Path.GetFileName(model));
        Draw();
        Report("Model observation saved.");
    }

    StackPanel MediaControls(Article article, IEnumerable<Exhibit> exhibits)
    {
        var panel = Column();
        foreach (var item in exhibits.Where(e => e.Source == article.Id))
        {
            var kind = Path.GetExtension(item.File).TrimStart('.');
            panel.Children.Add(
                Card(
                    Column(
                        Split(
                            Row(Chip(kind, Blue), Text(item.Model, 12, Muted)),
                            Row(
                                Job(
                                    "Open",
                                    async ct =>
                                    {
                                        var file = await StorageFile.GetFileFromPathAsync(item.File);
                                        await Windows.System.Launcher.LaunchFileAsync(file);
                                    }
                                ),
                                Job("Analyze", ct => Analyze(item, ct))
                            )
                        ),
                        Text(
                            item.Description.Length == 0 ? "Awaiting analysis" : item.Description,
                            13.5,
                            Soft
                        )
                    ),
                    12
                )
            );
        }
        return panel;
    }
}
