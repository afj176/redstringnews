using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Newsroom;
using static RedString.Theme;

namespace RedString;

/// <summary>
/// The Recordings setting beside the inference settings (ui.md 11.3), and the speech model each
/// Recommended pick works with (ui.md 11.8). The speech model runs on audio.cpp (models.md 1.11).
/// </summary>
public sealed partial class DeskWindow
{
    /// <summary>How recordings are read right now (models.md 2.7 Choose).</summary>
    (string Route, string Path) SpeechRoute()
    {
        var model = desk.Setting("model");
        return Speech.Choose(
            desk.Setting("speech"),
            Models.SpeechModels(),
            AudioRuntimes.Current != null,
            File.Exists(model) && models.Projector.Length > 0
        );
    }

    /// <summary>Memory the speech model takes while a recording is written out, or 0.</summary>
    long RecordingsMemory() =>
        SpeechRoute() is ("audio.cpp", var path) && File.Exists(path) ? Speech.Memory(new FileInfo(path).Length) : 0;

    void UseForRecordings(string path)
    {
        if (!Available())
            return;
        hearing.Stop();
        desk.Set("speech", path);
        Draw();
        Notify("Recordings set", Speech.Name(path));
    }

    /// <summary>A short name for chips: the first word of the speech model's name.</summary>
    static string ShortSpeech(string path) => Speech.Name(path).Split(' ', '-')[0];

    /// <summary>The runtime line's speech part: which audio.cpp build runs recordings.</summary>
    string RecordingsRuntime()
    {
        if (SpeechRoute().Route != "audio.cpp" || AudioRuntimes.Current is not { } build)
            return "";
        return $" · recordings on audio.cpp {AudioRuntimes.Version} with {AudioRuntimes.Label(build)}"
            + (hearing.RuntimeInstalled ? "" : $" · {build.Bytes / 1_000_000:N0} MB download on first recording");
    }

    /// <summary>The fourth inference setting: which speech model writes out recordings.</summary>
    UIElement RecordingsSetting()
    {
        var setting = desk.Setting("speech");
        var found = Speech.Rank(Models.SpeechModels());
        bool runs = AudioRuntimes.Current != null;
        var options = new List<(string Key, string Text)>();
        string Where(string path) =>
            library?.FirstOrDefault(m => m.Path.Equals(path, StringComparison.OrdinalIgnoreCase)) is { } m
                ? $"{(m.Origin == "Downloaded" ? "Red String" : m.Origin)} · {Bytes(m.Bytes)}"
                : "";
        if (runs)
        {
            options.Add(("", found.Length > 0 ? "Automatic · " + Speech.Name(found[0]) : "Automatic · none found"));
            foreach (var path in found)
                options.Add((path, $"{Speech.Name(path)} · {Where(path)}"));
            foreach (var pick in Speech.Picks.Where(p => !found.Any(f => Speech.PickFor(f) == p)))
                options.Add(("download:" + pick.File, $"Download {pick.Name} · {pick.Languages} · {Bytes(pick.Bytes)}"));
        }
        else
            options.Add(("", "Automatic"));
        options.Add(("model", "With the model itself"));
        options.Add(("off", "Off"));
        if (setting.Length > 0 && !options.Any(o => o.Key == setting))
            options.Add((setting, Path.GetFileName(setting)));
        if (runs)
            options.Add(("browse", "Choose a speech model file…"));
        var box = new ComboBox
        {
            Header = "Recordings",
            MinWidth = 220,
            MaxWidth = 340,
            ItemsSource = options.Select(o => o.Text).ToArray(),
            SelectedIndex = Math.Max(0, options.FindIndex(o => o.Key == setting)),
        };
        ToolTipService.SetToolTip(box, "The speech model writes out recordings you bring in, with times marked. It runs beside the investigation model on audio.cpp.");
        box.SelectionChanged += async (_, _) =>
        {
            if (box.SelectedIndex < 0 || options[box.SelectedIndex].Key == setting)
                return;
            var key = options[box.SelectedIndex].Key;
            if (key.StartsWith("download:"))
            {
                box.SelectedIndex = Math.Max(0, options.FindIndex(o => o.Key == setting));
                var pick = Speech.Picks.First(p => "download:" + p.File == key);
                _ = Fetch(Speech.Repo, pick.Weight, null, true);
                return;
            }
            if (key == "browse")
            {
                try
                {
                    var f = await Pick(".gguf");
                    if (f == null)
                    {
                        box.SelectedIndex = Math.Max(0, options.FindIndex(o => o.Key == setting));
                        return;
                    }
                    if (Gguf.Read(f.Path) is not { IsSpeech: true })
                        throw new InvalidDataException("That file is not a speech model audio.cpp can run.");
                    SetLines("imports", Lines("imports").Append(f.Path));
                    key = f.Path;
                    _ = ScanLibrary();
                }
                catch (Exception e)
                {
                    Fail(e);
                    box.SelectedIndex = Math.Max(0, options.FindIndex(o => o.Key == setting));
                    return;
                }
            }
            if (!Available())
                return;
            hearing.Stop();
            desk.Set("speech", key);
            Report("Saved.");
            Draw();
        };
        var route = SpeechRoute();
        var note = route switch
        {
            ("audio.cpp", var p) => Text($"Written out by {Speech.Name(p)} on audio.cpp", 12.5, Muted),
            ("model", _) => Text("The investigation model hears recordings itself", 12.5, Muted),
            _ when !runs => Text("audio.cpp has no build for this PC; the model's audio projector is the way", 12.5, Muted),
            _ => Text("Recordings are not written out", 12.5, Amber),
        };
        note.MaxWidth = 340;
        note.TextWrapping = TextWrapping.Wrap;
        return Column(6, box, note);
    }
}
