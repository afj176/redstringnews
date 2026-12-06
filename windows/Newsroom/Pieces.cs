namespace Newsroom;

/// <summary>Where one piece of a long job stands (ui.md 4.5).</summary>
public enum Step
{
    Waiting,
    Running,
    Done,
    Failed,
    Stopped,
}

/// <summary>
/// One part of a long job, such as one source in a wire refresh. It can be stopped on its own
/// while the rest of the job carries on, and a failed piece can be put back in line.
/// </summary>
public sealed class Piece
{
    readonly Pieces owner;
    CancellationTokenSource? stop;
    bool stopAsked;
    bool again;

    internal Piece(Pieces owner, string name)
    {
        this.owner = owner;
        Name = name;
    }

    public string Name { get; }
    public Step State { get; private set; } = Step.Waiting;
    public string Note { get; private set; } = "";

    /// <summary>Waiting or running, and so can still be stopped.</summary>
    public bool Live => State is Step.Waiting or Step.Running;

    /// <summary>A failed piece of a job that is still going can be tried again.</summary>
    public bool CanRetry => State == Step.Failed && !owner.Closed;

    public void Stop()
    {
        lock (owner.Gate)
        {
            if (!Live)
                return;
            stopAsked = true;
            if (State == Step.Waiting)
                Set(Step.Stopped, "Skipped");
            else
                stop?.Cancel();
        }
        owner.Touch();
    }

    public void Retry()
    {
        lock (owner.Gate)
        {
            if (!CanRetry)
                return;
            again = true;
            stopAsked = false;
            Set(Step.Waiting, "");
        }
        owner.Touch();
    }

    internal bool StopAsked
    {
        get
        {
            lock (owner.Gate)
                return stopAsked;
        }
    }

    internal bool Begin(CancellationTokenSource source)
    {
        lock (owner.Gate)
        {
            if (State != Step.Waiting)
                return false;
            again = false;
            stop = source;
            Set(Step.Running, "");
        }
        owner.Touch();
        return true;
    }

    internal void End(Step state, string note)
    {
        lock (owner.Gate)
        {
            stop = null;
            Set(state, note);
        }
        owner.Touch();
    }

    internal bool TakeRetry()
    {
        lock (owner.Gate)
        {
            if (!again)
                return false;
            again = false;
            return State == Step.Waiting;
        }
    }

    void Set(Step state, string note)
    {
        State = state;
        Note = note;
    }
}

/// <summary>
/// The pieces a running job has reported. The app sets <see cref="Current"/> around a job, so
/// engine code adds pieces without passing anything through; with no job the pieces are kept
/// privately and still work.
/// </summary>
public sealed class Pieces
{
    static readonly AsyncLocal<Pieces?> current = new();

    internal readonly object Gate = new();
    readonly List<Piece> list = [];

    /// <summary>The pieces of the job running on this flow of work, if the app is watching.</summary>
    public static Pieces? Current
    {
        get => current.Value;
        set => current.Value = value;
    }

    /// <summary>Raised from any thread whenever a piece is added or changes.</summary>
    public event Action? Changed;

    /// <summary>The job has ended: nothing more can be retried.</summary>
    public bool Closed { get; private set; }

    public IReadOnlyList<Piece> All
    {
        get
        {
            lock (Gate)
                return [.. list];
        }
    }

    public void Close()
    {
        lock (Gate)
            Closed = true;
        foreach (var p in All)
            if (p.Live)
                p.End(Step.Stopped, "Stopped");
        Touch();
    }

    internal Piece Add(string name)
    {
        var p = new Piece(this, name);
        lock (Gate)
            list.Add(p);
        Touch();
        return p;
    }

    internal void Touch() => Changed?.Invoke();

    /// <summary>
    /// Runs <paramref name="body"/> for each item as its own piece, in order. A piece that is
    /// stopped is skipped and the rest carry on. An error that <paramref name="when"/> accepts
    /// (all, by default) fails only that piece: <paramref name="failed"/> records it and gives the
    /// note shown. Failed pieces put back in line run again at the end. Stopping the whole job
    /// (<paramref name="ct"/>) throws as usual.
    /// </summary>
    public static async Task Each<T>(
        IReadOnlyList<T> items,
        Func<T, string> name,
        CancellationToken ct,
        Func<T, CancellationToken, Task<string>> body,
        Func<T, Exception, string> failed,
        Func<Exception, bool>? when = null
    )
    {
        var owner = Current ?? new Pieces();
        var pieces = items.Select(i => owner.Add(name(i))).ToList();
        var line = new Queue<int>(Enumerable.Range(0, items.Count));
        while (line.Count > 0)
        {
            while (line.TryDequeue(out var i))
            {
                ct.ThrowIfCancellationRequested();
                var piece = pieces[i];
                using var stop = CancellationTokenSource.CreateLinkedTokenSource(ct);
                if (!piece.Begin(stop))
                    continue;
                try
                {
                    var note = await body(items[i], stop.Token);
                    piece.End(Step.Done, note);
                }
                catch (OperationCanceledException) when (!ct.IsCancellationRequested && piece.StopAsked)
                {
                    piece.End(Step.Stopped, "Stopped");
                }
                catch (Exception e) when (!ct.IsCancellationRequested && !piece.StopAsked && (when?.Invoke(e) ?? true))
                {
                    piece.End(Step.Failed, failed(items[i], e));
                }
                catch (Exception) when (!ct.IsCancellationRequested && piece.StopAsked)
                {
                    piece.End(Step.Stopped, "Stopped");
                }
                catch (Exception e)
                {
                    if (ct.IsCancellationRequested)
                        piece.End(Step.Stopped, "Stopped");
                    else
                        piece.End(Step.Failed, e.GetBaseException().Message);
                    throw;
                }
            }
            for (int i = 0; i < pieces.Count; i++)
                if (pieces[i].TakeRetry())
                    line.Enqueue(i);
        }
    }
}
