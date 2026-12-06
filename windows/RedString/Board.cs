using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using Newsroom;
using Windows.Foundation;
using Windows.System;
using Path = Microsoft.UI.Xaml.Shapes.Path;
using static RedString.Theme;

namespace RedString;

/// <summary>
/// The cork board: draggable evidence joined by sagging red yarn. Layout persists per case.
/// </summary>
sealed partial class Board : Grid
{
    sealed class Node(string id, string kind, Grid view, double width, Ellipse head)
    {
        public string Id => id;
        public string Kind => kind;
        public Grid View => view;
        public Ellipse Head => head;
        public double Width => width;
        public double X;
        public double Y;
        public Point Pin => new(X + Width / 2, Y + 9);
    }

    /// <summary>A connection drawn between two subjects (board.md 1).</summary>
    public sealed record Lead(string A, string B, string Title, uint Color, double Width, bool Accepted);

    sealed class Yarn(Node from, Node to, Lead? lead = null)
    {
        public bool Lead => lead != null;
        public Node From => from;
        public Node To => to;
        public readonly Path Shadow = Rope(Hex(0x000000, 120), 4.2);
        public readonly Path Main = Rope(Hex(0xC8302A, 215), 2.6);
        public readonly Path Fiber = Rope(Hex(0xEE857C, 150), 1.1);

        static Path Rope(Brush brush, double width) =>
            new()
            {
                Stroke = brush,
                StrokeThickness = width,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round,
                IsHitTestVisible = false,
            };

        public void Hang()
        {
            var (a, b) = (From.Pin, To.Pin);
            var length = Math.Sqrt(Math.Pow(a.X - b.X, 2) + Math.Pow(a.Y - b.Y, 2));
            var sag = Math.Clamp(length * .1, 10, 46);
            Curve(Shadow, a, b, sag, 2, 5);
            Curve(Main, a, b, sag, 0, 0);
            Curve(Fiber, a, b, sag, -.4, -.9);
        }

        static void Curve(Path path, Point a, Point b, double sag, double dx, double dy)
        {
            var figure = new PathFigure { StartPoint = new(a.X + dx, a.Y + dy) };
            figure.Segments.Add(
                new QuadraticBezierSegment
                {
                    Point1 = new((a.X + b.X) / 2 + dx, (a.Y + b.Y) / 2 + sag + dy),
                    Point2 = new(b.X + dx, b.Y + dy),
                }
            );
            var shape = new PathGeometry();
            shape.Figures.Add(figure);
            path.Data = shape;
        }

        /// <summary>
        /// A connection: the colour of its layer and the weight of its confidence, dashed until
        /// an editor accepts it, so a lead never reads as established.
        /// </summary>
        public void Dash()
        {
            Main.Stroke = Hex(lead!.Color, 230);
            Main.StrokeThickness = lead.Width;
            Fiber.Opacity = 0;
            Shadow.StrokeThickness = lead.Width + 1;
            if (lead.Accepted)
                return;
            Main.StrokeDashArray = [4, 3];
            Main.StrokeDashCap = PenLineCap.Round;
            Shadow.StrokeDashArray = [4, 3];
        }

        public void Glow(bool dim, bool hot)
        {
            var opacity = dim ? .16 : 1;
            Shadow.Opacity = Main.Opacity = opacity;
            Fiber.Opacity = Lead ? 0 : opacity;
            Main.Stroke = Lead ? Hex(lead!.Color, hot ? (byte)255 : (byte)230) : hot ? Hex(0xFF4A3D) : Hex(0xC8302A, 215);
            if (Lead)
                Main.StrokeThickness = lead!.Width + (hot ? 1 : 0);
        }
    }

    const double Wide = 1210;
    static WriteableBitmap? cork;
    readonly Canvas canvas = new() { Width = Wide, VerticalAlignment = VerticalAlignment.Top };
    readonly ScrollViewer viewer;
    readonly TextBlock zoomText = Label("100%", Soft);
    readonly List<Node> nodes = [];
    readonly List<Yarn> strings = [];
    readonly Action<Dictionary<string, Spot>> save;
    readonly Action<string> open;
    readonly Action addSubject;
    readonly bool full;
    readonly Action<bool>? setFull;
    bool fitted;
    int top = 10;

    public Board(
        CaseFile file,
        Func<long, Article> article,
        IReadOnlyList<Exhibit> exhibits,
        IReadOnlyList<Figure> figures,
        Action<Dictionary<string, Spot>> save,
        Action<string> open,
        Action addSubject,
        IReadOnlyList<Lead>? leads = null,
        bool full = false,
        Action<bool>? setFull = null
    )
    {
        this.save = save;
        this.open = open;
        this.addSubject = addSubject;
        this.full = full;
        this.setFull = setFull;
        canvas.Background = new ImageBrush
        {
            ImageSource = cork ??= Cork(),
            Stretch = Stretch.UniformToFill,
        };
        Build(file, article, exhibits, figures, leads ?? []);
        Arrange(file.Meta.Layout);

        viewer = new ScrollViewer
        {
            Content = canvas,
            ZoomMode = ZoomMode.Enabled,
            MinZoomFactor = .35f,
            MaxZoomFactor = 1.6f,
            HorizontalScrollMode = ScrollMode.Enabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Background = Hex(0x2A1B0C),
        };
        viewer.ViewChanged += (_, _) => zoomText.Text = $"{viewer.ZoomFactor * 100:0}%";
        viewer.SizeChanged += (_, _) =>
        {
            if (!fitted)
                FitWidth();
            else
                Cover();
        };
        Children.Add(viewer);
        BuildToolbar();
        CornerRadius = new CornerRadius(8);
        BorderBrush = Hex(0x4A3018);
        BorderThickness = new Thickness(6);
    }

    void FitWidth()
    {
        if (viewer.ViewportWidth <= 0)
            return;
        fitted = true;
        Cover();
        var zoom = (float)Math.Clamp(viewer.ActualWidth / Wide, .35, full ? 1.6 : 1.15);
        DispatcherQueue.TryEnqueue(() => viewer.ChangeView(0, 0, zoom, true));
    }

    /// <summary>Cork always reaches the bottom of the frame.</summary>
    void Cover()
    {
        var zoom = Math.Clamp(viewer.ActualWidth / Wide, .35, full ? 1.6 : 1.15);
        canvas.Height = Math.Max(canvas.Height, viewer.ActualHeight / zoom);
    }

    void BuildToolbar()
    {
        var filter = new ComboBox
        {
            ItemsSource = new[] { "Everything", "Claims", "Clippings", "Exhibits", "People", "Places and things" },
            SelectedIndex = 0,
            MinWidth = 120,
        };
        AutomationProperties.SetName(filter, "Show on board");
        filter.SelectionChanged += (_, _) =>
        {
            string[] kinds = ["", "claim", "source", "exhibit", "person", "subject"];
            var kind = kinds[Math.Max(0, filter.SelectedIndex)];
            foreach (var n in nodes)
                n.View.Opacity = kind == "" || n.Kind == kind ? 1 : .25;
        };
        void Zoom(float by) =>
            viewer.ChangeView(null, null, Math.Clamp(viewer.ZoomFactor + by, .35f, 1.6f));
        zoomText.MinWidth = 42;
        zoomText.TextAlignment = TextAlignment.Center;
        var add = Act("Add subject", addSubject, icon: "");
        AutomationProperties.SetName(add, "Add a person, place or thing to the board");
        var bar = Row(
            6,
            add,
            filter,
            IconButton("", "Zoom out", () => Zoom(-.1f)),
            zoomText,
            IconButton("", "Zoom in", () => Zoom(.1f)),
            IconButton("", "Fit board", FitWidth),
            IconButton(
                "",
                "Reset layout",
                () =>
                {
                    Arrange([]);
                    Cover();
                    save([]);
                }
            )
        );
        // Full screen (ui.md 9.2): the board alone fills the screen; F11 and Esc do the same.
        if (setFull != null)
            bar.Children.Add(
                IconButton(full ? "" : "", full ? "Leave full screen (Esc)" : "Full screen (F11)", () => setFull(!full))
            );
        Children.Add(
            new Border
            {
                Child = bar,
                Background = Hex(0x0D0A07, 235),
                BorderBrush = Edge,
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(6),
                Padding = new Thickness(8),
                Margin = new Thickness(14),
                HorizontalAlignment = HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Bottom,
            }
        );
    }

    // ---- Evidence ------------------------------------------------------------------

    void Build(
        CaseFile file,
        Func<long, Article> article,
        IReadOnlyList<Exhibit> exhibits,
        IReadOnlyList<Figure> figures,
        IReadOnlyList<Lead> leads
    )
    {
        var claims = file.Draft.Claims;
        var cited = claims.Select(c => c.Source).Distinct().ToArray();
        var sources = new Dictionary<long, Node>();
        foreach (var id in cited)
            sources[id] = Add($"s{id}", "source", Clipping(article(id)), 278);
        var claimNodes = new List<Node>();
        for (int i = 0; i < claims.Length; i++)
        {
            var node = Add($"c{i}", "claim", Note(claims[i], i, file.Meta.State(i)), 248);
            claimNodes.Add(node);
            Tie(node, sources[claims[i].Source]);
        }
        if (!string.IsNullOrWhiteSpace(file.Draft.OpenQuestion))
            Add("q", "question", Sticky(file.Draft.OpenQuestion), 224);
        // People, organizations, places, things and events, each tied to what mentions it.
        void Connect(Node node, string name)
        {
            bool tied = false;
            for (int j = 0; j < claims.Length; j++)
                if (
                    (claims[j].Text + " " + claims[j].Quote).Contains(
                        name,
                        StringComparison.OrdinalIgnoreCase
                    )
                )
                {
                    Tie(node, claimNodes[j]);
                    tied = true;
                }
            if (tied)
                return;
            foreach (
                var (id, source) in sources
                    .Where(p =>
                        (article(p.Key).Title + " " + article(p.Key).Body).Contains(
                            name,
                            StringComparison.OrdinalIgnoreCase
                        )
                    )
                    .Take(1)
            )
                Tie(node, source);
        }
        var named = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var person in file.Meta.People)
        {
            named.Add(person.Name);
            var figure = figures.FirstOrDefault(f =>
                f.Name.Equals(person.Name, StringComparison.OrdinalIgnoreCase)
            );
            var node = Add(
                "p" + person.Name,
                "person",
                Portrait(person.Name, "person", person.Role, figure, person.Legal),
                figure?.HasPicture == true ? 232 : 224
            );
            Connect(node, person.Name);
        }
        foreach (var f in figures.Where(f => f.Kind != "person" && !named.Contains(f.Name)))
            Connect(
                Add("f" + f.Name, "subject", Portrait(f.Name, f.Kind, f.Role, f, null), f.HasPicture ? 232 : 224),
                f.Name
            );
        foreach (var e in exhibits.Where(e => sources.ContainsKey(e.Source)))
            Tie(Add("e" + e.Id, "exhibit", Polaroid(e), 206), sources[e.Source]);
        // Possible links the connection finder proposed between subjects on the board.
        Node? Subject(string name)
        {
            var key = Desk.NameKey(name);
            return nodes.FirstOrDefault(n =>
                n.Kind is "person" or "subject" && Desk.NameKey(n.Id[1..]) == key
            );
        }
        foreach (var lead in leads)
            if (Subject(lead.A) is { } from && Subject(lead.B) is { } to && from != to
                && !strings.Any(s => s.Lead && (s.From == from && s.To == to || s.From == to && s.To == from)))
            {
                var yarn = new Yarn(from, to, lead);
                yarn.Dash();
                strings.Add(yarn);
            }
        // Yarn hangs over the papers and under the pin heads, as on the wall.
        foreach (var s in strings)
            foreach (var path in new[] { s.Shadow, s.Main, s.Fiber })
            {
                Canvas.SetZIndex(path, 5000);
                canvas.Children.Add(path);
            }
    }

    Node Add(string id, string kind, (FrameworkElement Paper, string Name, uint Pin) card, double width)
    {
        var view = new Grid
        {
            Width = width,
            RenderTransformOrigin = new(.5, 0),
            RenderTransform = new RotateTransform { Angle = Tilt(id) },
            ManipulationMode = ManipulationModes.TranslateX | ManipulationModes.TranslateY,
        };
        card.Paper.Margin = new Thickness(0, 9, 0, 0);
        card.Paper.Shadow = new ThemeShadow();
        card.Paper.Translation = new(0, 0, 22);
        view.Children.Add(card.Paper);
        // A focusable, named layer gives keyboard and screen-reader users the same card.
        var focus = Tile(new Border(), card.Name, () => open(id), Clear, Clear, Clear);
        focus.VerticalAlignment = VerticalAlignment.Stretch;
        focus.IsHitTestVisible = false;
        view.Children.Add(focus);
        var node = new Node(id, kind, view, width, PinHead(card.Pin));
        Canvas.SetZIndex(node.Head, 6000);
        canvas.Children.Add(node.Head);
        focus.GotFocus += (_, _) => Highlight(node);
        focus.LostFocus += (_, _) => Highlight(null);
        focus.KeyDown += (_, e) =>
        {
            var (dx, dy) = e.Key switch
            {
                VirtualKey.Left => (-16, 0),
                VirtualKey.Right => (16, 0),
                VirtualKey.Up => (0, -16),
                VirtualKey.Down => (0, 16),
                _ => (0, 0),
            };
            if (dx == 0 && dy == 0)
                return;
            e.Handled = true;
            Move(node, dx, dy);
            Save();
        };
        view.ManipulationStarting += (_, e) => e.Container = canvas;
        view.ManipulationStarted += (_, _) =>
        {
            Canvas.SetZIndex(view, ++top);
            view.Opacity = .94;
        };
        view.ManipulationDelta += (_, e) =>
            Move(node, e.Delta.Translation.X, e.Delta.Translation.Y);
        view.ManipulationCompleted += (_, _) =>
        {
            view.Opacity = 1;
            Save();
        };
        view.Tapped += (_, _) => open(id);
        view.PointerEntered += (_, _) => Highlight(node);
        view.PointerExited += (_, _) => Highlight(null);
        nodes.Add(node);
        canvas.Children.Add(view);
        return node;
    }

    void Tie(Node from, Node to) => strings.Add(new(from, to));

    void Move(Node n, double dx, double dy)
    {
        n.X = Math.Clamp(n.X + dx, 4, Wide - n.Width - 4);
        n.Y = Math.Clamp(n.Y + dy, 4, canvas.Height - 80);
        Place(n);
        foreach (var s in strings.Where(s => s.From == n || s.To == n))
            s.Hang();
    }

    static void Place(Node n)
    {
        Canvas.SetLeft(n.View, n.X);
        Canvas.SetTop(n.View, n.Y);
        Canvas.SetLeft(n.Head, n.Pin.X - 9);
        Canvas.SetTop(n.Head, n.Pin.Y - 9);
    }

    void Save() => save(nodes.ToDictionary(n => n.Id, n => new Spot(n.X, n.Y)));

    void Highlight(Node? node)
    {
        foreach (var s in strings)
        {
            bool mine = node != null && (s.From == node || s.To == node);
            s.Glow(node != null && !mine, mine);
        }
    }

    /// <summary>Claims down the outer columns, clippings inside them, so strings stay short.</summary>
    void Arrange(Dictionary<string, Spot> layout)
    {
        double[] lanes = [22, 306, 616, 928];
        double[] floor = [44, 70, 44, 70];
        var claims = nodes.Where(n => n.Kind == "claim").ToArray();
        var sources = nodes.Where(n => n.Kind == "source").ToArray();
        void Put(Node n, int lane, double height)
        {
            var sway = Hash(n.Id) % 13;
            n.X = lanes[lane] + sway;
            n.Y = floor[lane];
            floor[lane] += height + 26;
        }
        var side = new Dictionary<Node, int>();
        for (int i = 0; i < sources.Length; i++)
        {
            side[sources[i]] = i % 2;
            Put(sources[i], 1 + i % 2, 250);
        }
        foreach (var claim in claims)
        {
            var source = strings.First(s => s.From == claim).To;
            var lane = side[source] == 0 ? 0 : 3;
            if (floor[lane] > floor[3 - lane] + 300)
                lane = 3 - lane;
            Put(claim, lane, 218);
        }
        foreach (var n in nodes.Where(n => n.Kind is not ("claim" or "source")))
        {
            var lane = Array.IndexOf(floor, floor.Min());
            Put(
                n,
                lane,
                n.Kind == "exhibit" ? 250
                    : n.Kind == "question" ? 220
                    : n.Width == 232 ? 390
                    : 270
            );
        }
        foreach (var n in nodes)
            if (layout.TryGetValue(n.Id, out var spot))
                (n.X, n.Y) = (Math.Clamp(spot.X, 4, Wide - n.Width - 4), Math.Max(4, spot.Y));
        canvas.Height = Math.Max(
            Math.Max(820, floor.Max() + 120),
            nodes.Count == 0 ? 0 : nodes.Max(n => n.Y) + 320
        );
        foreach (var n in nodes)
            Place(n);
        foreach (var s in strings)
            s.Hang();
    }

    static uint Hash(string s) => s.Aggregate(2166136261u, (h, c) => (h ^ c) * 16777619u);

    static double Tilt(string id) => Hash(id + "tilt") % 70 / 10d - 3.5;

    // ---- Paper ---------------------------------------------------------------------

    static (FrameworkElement, string, uint) Note(Claim claim, int index, string state)
    {
        var text = Text(claim.Text, 15, PaperInk).Clamp(6);
        text.FontFamily = Typewriter;
        text.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
        text.LineHeight = 20;
        var (stamp, tone) = state switch
        {
            "verified" => ("Verified", Hex(0x2F7A3A)),
            "disputed" => ("Disputed", Hex(0xB3261E)),
            _ => ("Unverified", Hex(0x7A6335)),
        };
        var mark = new Border
        {
            Child = Stamp(stamp, tone),
            HorizontalAlignment = HorizontalAlignment.Right,
            RenderTransformOrigin = new(.5, .5),
            RenderTransform = new RotateTransform { Angle = -5 },
        };
        var body = Column(9, Label($"Claim {index + 1:00}", Hex(0x9A2A20)), text, mark);
        return (
            new Border
            {
                Child = body,
                Padding = new Thickness(18, 18, 16, 14),
                Background = Hex(0xF5E29A),
            },
            $"Claim {index + 1}, {state}: {claim.Text}",
            0xC8302A
        );
    }

    static Border Stamp(string text, SolidColorBrush tone)
    {
        var t = Display(text, 13, tone);
        t.CharacterSpacing = 60;
        return new()
        {
            Child = t,
            BorderBrush = tone,
            BorderThickness = new Thickness(2),
            Padding = new Thickness(7, 2, 7, 2),
            Opacity = .85,
        };
    }

    static (FrameworkElement, string, uint) Clipping(Article a)
    {
        var head = Display(a.Title, 21, Hex(0x1A1612)).Clamp(4);
        var body = Text(a.Body, 12.5, Hex(0x3B3225)).Clamp(5);
        body.FontFamily = Serif;
        body.LineHeight = 17;
        var rule = new Border { Height = 1, Background = Hex(0x1A1612, 90) };
        var stack = Column(
            7,
            Label(a.Domain + "  ·  " + a.Date[..Math.Min(10, a.Date.Length)], Hex(0x6B4F2A), 10),
            head,
            rule
        );
        if (a.Body.Length > 0)
            stack.Children.Add(body);
        return (
            new Border
            {
                Child = stack,
                Padding = new Thickness(18),
                Background = Hex(0xF1E9D2),
            },
            "Source, " + a.Domain + ": " + a.Title,
            0x2A55A8
        );
    }

    static (FrameworkElement, string, uint) Sticky(string question)
    {
        var text = Text(question, 20, PaperInk).Clamp(6);
        text.FontFamily = Hand;
        text.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
        return (
            new Border
            {
                Child = Column(8, Label("Open question", Hex(0x7A2450)), text),
                Padding = new Thickness(18),
                MinHeight = 160,
                Background = Hex(0xF4A8C4),
            },
            "Open question: " + question,
            0xE8C63A
        );
    }

    public static string KindName(string kind) =>
        kind switch
        {
            "person" => "Person",
            "organization" => "Organization",
            "place" => "Place",
            "event" => "Event",
            _ => "Thing",
        };

    public static string KindGlyph(string kind) =>
        kind switch
        {
            "person" => "",
            "organization" => "",
            "place" => "",
            "event" => "",
            _ => "",
        };

    /// <summary>
    /// A subject's card: a mounted photograph with its credit when there is one, otherwise a
    /// dark index card that invites the editor to find a picture.
    /// </summary>
    static (FrameworkElement, string, uint) Portrait(
        string name,
        string kind,
        string role,
        Figure? figure,
        string? legal
    )
    {
        var legalTone =
            legal == "cleared" ? Hex(0x2F7A3A)
            : legal == "flagged" ? Hex(0xB3261E)
            : Hex(0x8A6A1F);
        var spoken = $"{KindName(kind)}: {name}" + (role.Length > 0 ? ", " + role : "") + (legal != null ? ", legal " + legal : "");
        if (figure?.HasPicture == true)
        {
            var photo = new Grid { Height = 196, Background = Hex(0x2A221A) };
            photo.Children.Add(
                new Image
                {
                    Source = new BitmapImage(new Uri(figure.File)) { DecodePixelWidth = 440 },
                    Stretch = Stretch.UniformToFill,
                }
            );
            if (!figure.Confirmed)
                photo.Children.Add(
                    new Border
                    {
                        Child = Label("Unconfirmed match", Hex(0x1A1612), 10),
                        Background = Hex(0xE8C63A),
                        Padding = new Thickness(6, 2, 6, 2),
                        Margin = new Thickness(6),
                        HorizontalAlignment = HorizontalAlignment.Left,
                        VerticalAlignment = VerticalAlignment.Bottom,
                    }
                );
            var title = Display(name, 20, PaperInk).Clamp(2);
            var stack = Column(
                4,
                photo,
                Row(6, Label(KindName(kind), Hex(0x9A2A20), 10), legal != null ? Label("Legal · " + legal, legalTone, 10) : new Grid()),
                title
            );
            if (role.Length > 0)
            {
                var caption = Text(role, 13, Hex(0x3B3225)).Clamp(2);
                caption.FontFamily = Serif;
                stack.Children.Add(caption);
            }
            var credit = string.Join(" · ", new[] { figure.Credit, figure.License }.Where(x => x.Length > 0));
            if (credit.Length > 0)
                stack.Children.Add(Label("Photo: " + credit, Hex(0x7A6A52), 9).Clamp(1));
            stack.Children[1].SetValue(MarginProperty, new Thickness(0, 6, 0, 0));
            return (
                new Border
                {
                    Child = stack,
                    Padding = new Thickness(10, 10, 10, 12),
                    Background = Hex(0xF6EFDE),
                },
                spoken + (figure.Confirmed ? ", with photo" : ", with an unconfirmed photo"),
                kind == "person" ? 0xF0EADBu : 0x2A55A8u
            );
        }
        var blank = new Border
        {
            Height = 74,
            Background = Hex(0x2A231B),
            CornerRadius = new CornerRadius(3),
            Child = Glyph(KindGlyph(kind), 30, Hex(0x6E6250)),
        };
        var body = Column(
            5,
            blank,
            Row(6, Label(KindName(kind), Red), legal != null ? Label("Legal · " + legal, legal == "cleared" ? Green : legal == "flagged" ? Red : Amber) : new Grid()),
            Display(name, 21).Clamp(2)
        );
        if (role.Length > 0)
            body.Children.Add(Text(role, 13, Soft).Clamp(3));
        body.Children.Add(Label("No picture · open to find one", Muted, 10));
        return (
            new Border
            {
                Child = body,
                Padding = new Thickness(14, 14, 14, 14),
                Background = Hex(0x1F1A14),
                BorderBrush = Hex(0x3B3225),
                BorderThickness = new Thickness(1),
            },
            spoken + ", no picture yet",
            kind == "person" ? 0xF0EADBu : 0x2A55A8u
        );
    }

    static (FrameworkElement, string, uint) Polaroid(Exhibit e)
    {
        var extension = System.IO.Path.GetExtension(e.File).ToLowerInvariant();
        FrameworkElement picture;
        if (extension is ".png" or ".jpg" or ".jpeg" && File.Exists(e.File))
            picture = new Image
            {
                Source = new BitmapImage(new Uri(e.File)) { DecodePixelWidth = 360 },
                Stretch = Stretch.UniformToFill,
            };
        else
            picture = new Border
            {
                Background = Hex(0x3A3027),
                Child = Glyph(extension == ".wav" ? "" : "", 34, Soft),
            };
        var frame = new Grid { Height = 160 };
        frame.Children.Add(picture);
        var caption = Text(
                e.Description.Length == 0 ? "Awaiting analysis" : e.Description,
                15,
                PaperInk
            )
            .Clamp(2);
        caption.FontFamily = Hand;
        caption.FontWeight = Microsoft.UI.Text.FontWeights.Bold;
        caption.TextAlignment = TextAlignment.Center;
        return (
            new Border
            {
                Child = Column(8, frame, caption),
                Padding = new Thickness(12, 14, 12, 12),
                Background = Hex(0xF6EFDE),
            },
            "Exhibit: " + caption.Text,
            0x2F7A3A
        );
    }

    static Ellipse PinHead(uint color)
    {
        var shine = new RadialGradientBrush
        {
            Center = new(.36, .3),
            GradientOrigin = new(.36, .3),
            RadiusX = .75,
            RadiusY = .75,
        };
        shine.GradientStops.Add(new() { Color = Tint(0xFFFFFF), Offset = 0 });
        shine.GradientStops.Add(new() { Color = Tint(color), Offset = .38 });
        var dark =
            ((color >> 16 & 255) * 2 / 5 << 16)
            | ((color >> 8 & 255) * 2 / 5 << 8)
            | (color & 255) * 2 / 5;
        shine.GradientStops.Add(new() { Color = Tint(dark), Offset = 1 });
        var head = new Ellipse
        {
            Width = 18,
            Height = 18,
            Fill = shine,
            IsHitTestVisible = false,
        };
        return head;
    }

    /// <summary>Cork texture, generated once so no image ships for it.</summary>
    static WriteableBitmap Cork()
    {
        const int w = 1480,
            h = 1000;
        var random = new Random(207);
        var pixels = new byte[w * h * 4];
        var grain = new float[w * h];
        for (int i = 0; i < grain.Length; i++)
            grain[i] = (float)(random.NextDouble() - .5) * 20;
        for (int k = 0; k < 17000; k++)
        {
            int cx = random.Next(w),
                cy = random.Next(h),
                r = random.Next(1, 5);
            float tone = random.Next(3) == 0 ? random.Next(8, 26) : -random.Next(8, 40);
            for (int y = Math.Max(0, cy - r); y <= Math.Min(h - 1, cy + r); y++)
                for (int x = Math.Max(0, cx - r); x <= Math.Min(w - 1, cx + r); x++)
                    if ((x - cx) * (x - cx) + (y - cy) * (y - cy) <= r * r)
                        grain[y * w + x] += tone * .7f;
        }
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                double dx = (x - w * .42) / w,
                    dy = (y - h * .36) / h;
                var light = 1.04 - 1.0 * (dx * dx + dy * dy);
                int i = (y * w + x) * 4;
                byte C(int v) => (byte)Math.Clamp((v + grain[y * w + x]) * light, 0, 255);
                pixels[i] = C(64);
                pixels[i + 1] = C(106);
                pixels[i + 2] = C(152);
                pixels[i + 3] = 255;
            }
        var bitmap = new WriteableBitmap(w, h);
        using var stream = bitmap.PixelBuffer.AsStream();
        stream.Write(pixels);
        bitmap.Invalidate();
        return bitmap;
    }
}
