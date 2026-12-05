using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Newsroom;
using static RedString.Theme;

namespace RedString;

public sealed partial class DeskWindow
{
    // ---- Hardware strip ------------------------------------------------------------

    /// <summary>
    /// One small tile per processor, memory, GPU and NPU, with live usage while the page is
    /// on screen. Details sit in each tile's tooltip.
    /// </summary>
    UIElement HardwareStrip()
    {
        var machine = Machine.Current;
        var adapters = Devices.Adapters();
        var cpu = Devices.Cpu();
        var updates = new List<Action<Reading>>();

        (double, string)? Load(double? percent) =>
            percent is double p ? (p / 100, $"{p:0}%") : null;

        (double, string)? Filled(long? used, long total) =>
            used is long u && total > 0
                ? (Math.Min(1, u / (double)total), $"{Bytes(u)} / {Bytes(total)}")
                : null;

        UIElement Meter(string name, Func<Reading, (double Share, string Text)?> read)
        {
            var value = Label("…", Soft, 11.5);
            var bar = new ProgressBar { Maximum = 1, Background = Edge, MinHeight = 3 };
            AutomationProperties.SetName(bar, name);
            updates.Add(r =>
            {
                var now = read(r);
                value.Text = now?.Text ?? "—";
                bar.Value = now?.Share ?? 0;
            });
            return Column(3, Split(Label(name, Muted, 11), value), bar);
        }

        Border Tile(string kind, string name, bool runs, string details, params UIElement[] rows)
        {
            var title = Text(name, 13.5, Ink).Clamp(1);
            var head = Column(
                2,
                Label(runs ? kind + " · runs models" : kind, runs ? Green : Muted, 11),
                title
            );
            var tile = Card(Column(8, [head, .. rows]), 12);
            ToolTipService.SetToolTip(tile, name + "\n" + details + (runs ? "\nRuns models." : ""));
            return tile;
        }

        var tiles = new List<Border>();
        var cores =
            cpu.Efficient > 0
                ? $"{cpu.Cores} cores ({cpu.Performance} performance, {cpu.Efficient} efficient)"
                : $"{cpu.Cores} cores";
        tiles.Add(
            Tile(
                "CPU",
                cpu.Name,
                models.Backend == "cpu",
                $"{cores}, {cpu.Threads} threads"
                    + (cpu.Cache > 0 ? $"\n{Bytes(cpu.Cache)} L3 cache" : "")
                    + $"\n{Machine.Arch} · {string.Join(", ", cpu.Features)}",
                Meter("Usage", r => Load(r.Cpu))
            )
        );
        tiles.Add(
            Tile(
                "Memory",
                Bytes(Devices.InstalledRam) + " RAM",
                false,
                "Installed system memory.",
                Meter("In use", r => Filled(r.RamUsed, r.RamTotal))
            )
        );
        foreach (var a in adapters)
        {
            // NVIDIA's own library sees CUDA work that Windows counters miss.
            var twin = adapters.Where(x => x.Name == a.Name).ToList().IndexOf(a);
            AdapterReading Of(Reading r)
            {
                var windows = r.Adapters.GetValueOrDefault(a.Luid) ?? new(null, null, null);
                return r.Nvidia.TryGetValue(a.Name, out var cards) && twin < cards.Length
                    ? cards[twin] with
                    {
                        Load = cards[twin].Load ?? windows.Load,
                        Dedicated = cards[twin].Dedicated ?? windows.Dedicated,
                        Shared = windows.Shared,
                    }
                    : windows;
            }
            bool runs =
                models.Backend != "cpu"
                && a.Kind == DeviceKind.Gpu
                && machine.Gpus.Any(g => g.Name == a.Name);
            var rows = new List<UIElement> { Meter("Usage", r => Load(Of(r).Load)) };
            bool discrete = a.Kind == DeviceKind.Gpu && !a.Integrated && a.Dedicated > 0;
            if (a.Dedicated > 0)
                rows.Add(
                    Meter(discrete ? "VRAM" : "Reserved", r => Filled(Of(r).Dedicated, a.Dedicated))
                );
            else if (a.Shared > 0)
                rows.Add(Meter("Shared", r => Filled(Of(r).Shared, a.Shared)));
            if (Nvml.Supported(a.Name))
            {
                var extra = Label("", Muted, 11);
                updates.Add(r =>
                {
                    var x = Of(r);
                    extra.Text = string.Join(
                        " · ",
                        new[]
                        {
                            x.Temperature is double t ? $"{t:0} °C" : "",
                            x.Watts is double w
                                ? x.WattLimit is double cap ? $"{w:0} / {cap:0} W" : $"{w:0} W"
                                : "",
                        }.Where(s => s.Length > 0)
                    );
                });
                rows.Add(extra);
            }
            var details = new List<string>
            {
                a.Kind == DeviceKind.Npu ? "Neural processor"
                    : a.Integrated ? "Integrated graphics"
                    : "Graphics card",
            };
            if (a.Dedicated > 0)
                details.Add($"{Bytes(a.Dedicated)} {(discrete ? "dedicated" : "reserved")} memory");
            if (a.Shared > 0)
                details.Add($"{Bytes(a.Shared)} shared system memory");
            if (a.Driver.Length > 0)
                details.Add("Driver " + a.Driver);
            if (a.Kind == DeviceKind.Npu)
                details.Add("Models run on the GPU or CPU for now.");
            tiles.Add(
                Tile(
                    a.Kind == DeviceKind.Npu ? "NPU"
                        : a.Integrated ? "Integrated GPU"
                        : "GPU",
                    a.Name,
                    runs,
                    string.Join("\n", details),
                    [.. rows]
                )
            );
        }

        // Equal tiles that fill the row, wrapping when each would be narrower than 200.
        var strip = new Grid { ColumnSpacing = 10, RowSpacing = 10 };
        foreach (var t in tiles)
            strip.Children.Add(t);
        int laidOut = 0;
        strip.SizeChanged += (_, e) =>
        {
            var across = Math.Clamp((int)((e.NewSize.Width + 10) / 210), 1, tiles.Count);
            if (across == laidOut)
                return;
            laidOut = across;
            strip.ColumnDefinitions.Clear();
            strip.RowDefinitions.Clear();
            for (int c = 0; c < across; c++)
                strip.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
            for (int r = 0; r < (tiles.Count + across - 1) / across; r++)
                strip.RowDefinitions.Add(new() { Height = GridLength.Auto });
            for (int i = 0; i < tiles.Count; i++)
            {
                Grid.SetColumn(tiles[i], i % across);
                Grid.SetRow(tiles[i], i / across);
            }
        };
        Monitor(strip, updates);
        return strip;
    }

    /// <summary>Samples off the UI thread while the element is on screen.</summary>
    static void Monitor(FrameworkElement page, List<Action<Reading>> updates)
    {
        CancellationTokenSource? stop = null;
        page.Loaded += async (_, _) =>
        {
            stop?.Cancel();
            var ct = (stop = new()).Token;
            Sensors? sensors = null;
            try
            {
                sensors = await Task.Run(() => new Sensors());
                while (true)
                {
                    await Task.Delay(1000, ct);
                    var reading = await Task.Run(sensors.Read);
                    ct.ThrowIfCancellationRequested();
                    foreach (var update in updates)
                        update(reading);
                }
            }
            catch (OperationCanceledException) { }
            finally
            {
                sensors?.Dispose();
            }
        };
        page.Unloaded += (_, _) => stop?.Cancel();
    }
}
