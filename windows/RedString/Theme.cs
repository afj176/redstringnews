using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.UI;

namespace RedString;

/// <summary>Palette, type and building blocks shared by every page.</summary>
static class Theme
{
    public static SolidColorBrush Hex(uint rgb, byte alpha = 255) =>
        new(Tint(rgb, alpha));

    public static Color Tint(uint rgb, byte alpha = 255) =>
        Color.FromArgb(alpha, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);

    public static readonly SolidColorBrush Bg = Hex(0x14110D);
    public static readonly SolidColorBrush Chrome = Hex(0x0D0A07);
    public static readonly SolidColorBrush Surface = Hex(0x1C1813);
    public static readonly SolidColorBrush Raised = Hex(0x262019);
    public static readonly SolidColorBrush Edge = Hex(0x3A3126);
    public static readonly SolidColorBrush Ink = Hex(0xF0EADB);
    public static readonly SolidColorBrush Soft = Hex(0xCFC5AF);
    public static readonly SolidColorBrush Muted = Hex(0xA1967F);
    public static readonly SolidColorBrush Yarn = Hex(0xC8302A);
    public static readonly SolidColorBrush Red = Hex(0xF0655B);
    public static readonly SolidColorBrush Amber = Hex(0xE8C67F);
    public static readonly SolidColorBrush Green = Hex(0x7FCB8B);
    public static readonly SolidColorBrush Blue = Hex(0x8DB4E8);
    public static readonly SolidColorBrush PaperInk = Hex(0x1F1A14);
    public static readonly SolidColorBrush Clear = Hex(0, 0);

    public static readonly FontFamily Mono = new("Cascadia Mono, Consolas");
    public static readonly FontFamily Condensed = new("Bahnschrift");
    public static readonly FontFamily Serif = new("Georgia");
    public static readonly FontFamily Typewriter = new("Courier New");
    public static readonly FontFamily Hand = new("Ink Free, Segoe Print");

    public static TextBlock Text(string s, double size = 14, Brush? color = null) =>
        new()
        {
            Text = s,
            FontSize = size,
            Foreground = color ?? Ink,
            TextWrapping = TextWrapping.Wrap,
        };

    public static TextBlock Clamp(this TextBlock t, int lines)
    {
        t.MaxLines = lines;
        t.TextTrimming = TextTrimming.CharacterEllipsis;
        return t;
    }

    public static TextBlock Selectable(this TextBlock t)
    {
        t.IsTextSelectionEnabled = true;
        return t;
    }

    public static TextBlock Label(string s, Brush? color = null, double size = 11)
    {
        var b = Text(s.ToUpperInvariant(), size, color ?? Muted);
        b.FontFamily = Mono;
        b.CharacterSpacing = 70;
        return b;
    }

    public static TextBlock Head(string s, double size = 20, Brush? color = null)
    {
        var b = Text(s, size, color);
        b.FontFamily = Condensed;
        b.FontStretch = Windows.UI.Text.FontStretch.SemiCondensed;
        b.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
        return b;
    }

    public static TextBlock Display(string s, double size, Brush? color = null)
    {
        var b = Head(s.ToUpperInvariant(), size, color);
        b.FontStretch = Windows.UI.Text.FontStretch.Condensed;
        b.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
        b.LineHeight = size * 1.08;
        b.TextLineBounds = TextLineBounds.Tight;
        return b;
    }

    public static FontIcon Glyph(string code, double size = 14, Brush? color = null) =>
        new()
        {
            Glyph = code,
            FontSize = size,
            Foreground = color ?? Ink,
        };

    public static StackPanel Row(params UIElement[] children) => Row(8, children);

    public static StackPanel Row(double gap, params UIElement[] children)
    {
        var p = new StackPanel { Orientation = Orientation.Horizontal, Spacing = gap };
        foreach (var c in children)
        {
            if (c is FrameworkElement f)
                f.VerticalAlignment = VerticalAlignment.Center;
            p.Children.Add(c);
        }
        return p;
    }

    public static StackPanel Column(params UIElement[] children) => Column(8, children);

    public static StackPanel Column(double gap, params UIElement[] children)
    {
        var p = new StackPanel { Spacing = gap };
        foreach (var c in children)
            p.Children.Add(c);
        return p;
    }

    /// <summary>Left content that stretches, right content that hugs.</summary>
    public static Grid Split(UIElement left, UIElement right, double gap = 12)
    {
        var g = new Grid { ColumnSpacing = gap };
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        g.Children.Add(left);
        Grid.SetColumn((FrameworkElement)right, 1);
        g.Children.Add(right);
        foreach (var child in g.Children)
            if (child is TextBlock or Border { Child: TextBlock })
                ((FrameworkElement)child).VerticalAlignment = VerticalAlignment.Center;
        return g;
    }

    /// <summary>Main and side columns that stack when there is no room for both.</summary>
    public static Grid MainSide(FrameworkElement main, FrameworkElement side, double sideWidth, bool sideFirst = false)
    {
        var g = new Grid { RowSpacing = 18 };
        var second = new ColumnDefinition { Width = new GridLength(sideWidth) };
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(second);
        g.RowDefinitions.Add(new() { Height = GridLength.Auto });
        g.RowDefinitions.Add(new() { Height = GridLength.Auto });
        g.ColumnSpacing = 20;
        Grid.SetColumn(side, 1);
        side.VerticalAlignment = main.VerticalAlignment = VerticalAlignment.Top;
        g.Children.Add(main);
        g.Children.Add(side);
        g.SizeChanged += (_, e) =>
        {
            bool compact = e.NewSize.Width < sideWidth + 440;
            second.Width = new GridLength(compact ? 0 : sideWidth);
            g.ColumnSpacing = compact ? 0 : 20;
            Grid.SetColumn(side, compact ? 0 : 1);
            Grid.SetRow(side, compact && !sideFirst ? 1 : 0);
            Grid.SetRow(main, compact && sideFirst ? 1 : 0);
        };
        return g;
    }

    /// <summary>Horizontal children that wrap onto new lines.</summary>
    public static Wrap Flow(double gap, params UIElement[] children)
    {
        var w = new Wrap { Gap = gap };
        foreach (var c in children)
            w.Children.Add(c);
        return w;
    }

    public static Border Card(UIElement child, double padding = 16) =>
        new()
        {
            Padding = new Thickness(padding),
            BorderBrush = Edge,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(6),
            Background = Surface,
            Child = child,
        };

    /// <summary>Card with a coloured spine on its left edge.</summary>
    public static Grid Spine(UIElement child, Brush color)
    {
        var g = new Grid();
        g.Children.Add(Card(child));
        g.Children.Add(
            new Border
            {
                Width = 3,
                Margin = new Thickness(0, 6, 0, 6),
                CornerRadius = new CornerRadius(2),
                HorizontalAlignment = HorizontalAlignment.Left,
                Background = color,
            }
        );
        return g;
    }

    public static Border Chip(string s, Brush? color = null, bool filled = false)
    {
        var tone = (SolidColorBrush)(color ?? Muted);
        var t = Label(s, tone, 10.5);
        t.TextWrapping = TextWrapping.NoWrap;
        return new()
        {
            Child = t,
            Padding = new Thickness(7, 2, 7, 3),
            CornerRadius = new CornerRadius(3),
            BorderThickness = new Thickness(1),
            BorderBrush = new SolidColorBrush(tone.Color) { Opacity = .45 },
            Background = new SolidColorBrush(tone.Color) { Opacity = filled ? .2 : .07 },
            VerticalAlignment = VerticalAlignment.Center,
        };
    }

    public static Ellipse Dot(Brush color, double size = 8) =>
        new()
        {
            Width = size,
            Height = size,
            Fill = color,
            VerticalAlignment = VerticalAlignment.Center,
        };

    public static Grid SectionTitle(string title, UIElement? trailing = null)
    {
        var g = Split(Head(title, 19), trailing ?? new Border());
        g.Padding = new Thickness(0, 0, 0, 8);
        g.BorderBrush = Edge;
        g.BorderThickness = new Thickness(0, 0, 0, 1);
        return g;
    }

    public static TextBlock Count(int n) => Label(n.ToString("00"), Red, 13);

    public static Button Act(
        string title,
        Action action,
        bool primary = false,
        string? icon = null
    )
    {
        var b = new Button { Padding = new Thickness(12, 6, 12, 7) };
        b.Content =
            icon == null
                ? title
                : Row(
                    8,
                    new FontIcon { Glyph = icon, FontSize = 13 },
                    new TextBlock { Text = title }
                );
        AutomationProperties.SetName(b, title);
        if (primary)
            Paint(b, Yarn, Hex(0xDA463E), Hex(0xA82620), Hex(0xDA463E), Hex(0xFFFFFF));
        b.Click += (_, _) => action();
        return b;
    }

    /// <summary>Dialogs live in the popup root, where theme dictionaries win, so they carry their own palette.</summary>
    public static ResourceDictionary DialogPalette()
    {
        var r = new ResourceDictionary();
        foreach (var (key, color) in new[]
        {
            ("ContentDialogTopOverlay", 0x211C16),
            ("ContentDialogBackground", 0x1A1612),
            ("ContentDialogBorderBrush", 0x443A2D),
            ("ContentDialogSeparatorBorderBrush", 0x3A3126),
            ("AccentButtonBackground", 0xC8302A),
            ("AccentButtonBackgroundPointerOver", 0xD9453D),
            ("AccentButtonBackgroundPressed", 0xA82620),
            ("AccentButtonForeground", 0xFFFFFF),
            ("AccentButtonForegroundPointerOver", 0xFFFFFF),
            ("AccentButtonForegroundPressed", 0xF4D6D3),
        })
            r[key] = Hex((uint)color);
        return r;
    }

    static void Paint(Button b, Brush rest, Brush over, Brush press, Brush border, Brush ink)
    {
        b.Resources["ButtonBackground"] = rest;
        b.Resources["ButtonBackgroundPointerOver"] = over;
        b.Resources["ButtonBackgroundPressed"] = press;
        foreach (var state in new[] { "", "PointerOver", "Pressed" })
        {
            b.Resources["ButtonBorderBrush" + state] = border;
            b.Resources["ButtonForeground" + state] = ink;
        }
    }

    public static Button IconButton(string icon, string name, Action action)
    {
        var b = new Button
        {
            Content = new FontIcon { Glyph = icon, FontSize = 13 },
            Padding = new Thickness(8, 7, 8, 7),
        };
        AutomationProperties.SetName(b, name);
        ToolTipService.SetToolTip(b, name);
        b.Click += (_, _) => action();
        return b;
    }

    /// <summary>Full-width button whose states keep the app palette.</summary>
    public static Button Tile(
        UIElement content,
        string name,
        Action action,
        Brush? rest = null,
        Brush? hover = null,
        Brush? border = null
    )
    {
        var b = new Button
        {
            Content = content,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalContentAlignment = VerticalAlignment.Stretch,
            Padding = new Thickness(14, 12, 14, 12),
            CornerRadius = new CornerRadius(6),
        };
        b.Resources["ButtonBackground"] = rest ?? Surface;
        b.Resources["ButtonBackgroundPointerOver"] = hover ?? Raised;
        b.Resources["ButtonBackgroundPressed"] = rest ?? Surface;
        b.Resources["ButtonBorderBrush"] = border ?? Edge;
        b.Resources["ButtonBorderBrushPointerOver"] = border ?? Hex(0x5E5140);
        b.Resources["ButtonBorderBrushPressed"] = border ?? Edge;
        AutomationProperties.SetName(b, name);
        b.Click += (_, _) => action();
        return b;
    }

    public static Border Empty(string glyph, string title, string body, params Button[] actions)
    {
        var row = Row(actions);
        row.HorizontalAlignment = HorizontalAlignment.Center;
        var head = Head(title, 21);
        head.HorizontalAlignment = HorizontalAlignment.Center;
        var text = Text(body, 14, Muted);
        text.TextAlignment = TextAlignment.Center;
        text.MaxWidth = 440;
        var icon = Glyph(glyph, 30, Red);
        var stack = Column(10, icon, head, text, row);
        stack.Margin = new Thickness(0, 22, 0, 22);
        return Card(stack);
    }

    public static string Bytes(double n) =>
        n >= 1L << 30 ? $"{n / (1L << 30):0.0} GB"
        : n >= 1L << 20 ? $"{n / (1L << 20):0} MB"
        : $"{n / 1024:0} KB";

    public static string Short(long n) =>
        n >= 1_000_000 ? $"{n / 1e6:0.#}M"
        : n >= 1000 ? $"{n / 1e3:0.#}K"
        : n.ToString();

    public static string Ago(string date)
    {
        if (
            !DateTime.TryParse(
                date,
                System.Globalization.CultureInfo.InvariantCulture,
                System.Globalization.DateTimeStyles.AdjustToUniversal
                    | System.Globalization.DateTimeStyles.AssumeUniversal,
                out var d
            )
        )
            return date;
        var span = DateTime.UtcNow - d;
        return span.TotalMinutes < 1 ? "just now"
            : span.TotalHours < 1 ? $"{(int)span.TotalMinutes}m ago"
            : span.TotalDays < 1 ? $"{(int)span.TotalHours}h ago"
            : span.TotalDays < 30 ? $"{(int)span.TotalDays}d ago"
            : d.ToLocalTime().ToString("d MMM yyyy");
    }
}

/// <summary>Minimal wrapping panel.</summary>
sealed partial class Wrap : Panel
{
    public double Gap { get; set; } = 8;

    protected override Windows.Foundation.Size MeasureOverride(Windows.Foundation.Size space) =>
        Flow(space.Width, false);

    protected override Windows.Foundation.Size ArrangeOverride(Windows.Foundation.Size size)
    {
        Flow(size.Width, true);
        return size;
    }

    Windows.Foundation.Size Flow(double width, bool arrange)
    {
        double x = 0,
            y = 0,
            line = 0,
            widest = 0;
        var row = new List<(UIElement Child, double X)>();
        void Place()
        {
            if (arrange)
                foreach (var (child, left) in row)
                    child.Arrange(
                        new(
                            left,
                            y + (line - child.DesiredSize.Height) / 2,
                            child.DesiredSize.Width,
                            child.DesiredSize.Height
                        )
                    );
            row.Clear();
        }
        foreach (var child in Children)
        {
            if (child.Visibility == Visibility.Collapsed)
                continue;
            if (!arrange)
                child.Measure(new(width, double.PositiveInfinity));
            var size = child.DesiredSize;
            // Layout rounding can arrange a hair narrower than was measured; that must not wrap a line.
            if (x > 0 && x + size.Width > width + 1)
            {
                Place();
                x = 0;
                y += line + Gap;
                line = 0;
            }
            row.Add((child, x));
            x += size.Width + Gap;
            widest = Math.Max(widest, x - Gap);
            line = Math.Max(line, size.Height);
        }
        Place();
        return new(widest, y + line);
    }
}
