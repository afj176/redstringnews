// windows/Newsroom/Pieces.cs: the pieces of one long job (ui.md 4.5.3). One source in a wire
// refresh is a piece: it can be stopped on its own while the rest of the job carries on, and a
// failed one can be put back in line. The app makes the current pieces with
// `Pieces.$current.withValue(pieces) { … }` around a work job (Windows: AsyncLocal).
import Foundation

/// Where one piece of a long job stands (ui.md 4.5).
public enum Step: String, Sendable {
    case waiting = "Waiting"
    case running = "Running"
    case done = "Done"
    case failed = "Failed"
    case stopped = "Stopped"
}

/// What the pieces of one job share: the lock, whether the job has ended, who is told of changes.
final class PiecesGate: @unchecked Sendable {
    let lock = NSLock()
    var closed = false
    var changed: (@Sendable () -> Void)?

    func touch() {
        lock.lock()
        let tell = changed
        lock.unlock()
        tell?()
    }
}

/// How a running piece is stopped: cancels its task, at once if the task comes later.
final class PieceStop: @unchecked Sendable {
    private let lock = NSLock()
    private var asked = false
    private var cancel: (@Sendable () -> Void)?

    func attach(_ cancel: @escaping @Sendable () -> Void) {
        lock.lock()
        let now = asked
        if !now { self.cancel = cancel }
        lock.unlock()
        if now { cancel() }
    }

    func fire() {
        lock.lock()
        asked = true
        let c = cancel
        cancel = nil
        lock.unlock()
        c?()
    }
}

/// One part of a long job, such as one source in a wire refresh.
public final class Piece: @unchecked Sendable {
    private let gate: PiecesGate
    private var stopper: PieceStop?
    private var stopAskedValue = false
    private var again = false
    private var stateValue = Step.waiting
    private var noteValue = ""

    public let name: String

    init(_ gate: PiecesGate, _ name: String) {
        self.gate = gate
        self.name = name
    }

    public var state: Step {
        gate.lock.lock()
        defer { gate.lock.unlock() }
        return stateValue
    }

    public var note: String {
        gate.lock.lock()
        defer { gate.lock.unlock() }
        return noteValue
    }

    /// Waiting or running, and so can still be stopped.
    public var live: Bool {
        let s = state
        return s == .waiting || s == .running
    }

    /// A failed piece of a job that is still going can be tried again.
    public var canRetry: Bool {
        gate.lock.lock()
        defer { gate.lock.unlock() }
        return stateValue == .failed && !gate.closed
    }

    /// Waiting: skipped at once (`Skipped`). Running: its task is cancelled.
    public func stop() {
        gate.lock.lock()
        let s = stateValue
        guard s == .waiting || s == .running else {
            gate.lock.unlock()
            return
        }
        stopAskedValue = true
        var fire: PieceStop?
        if s == .waiting {
            stateValue = .stopped
            noteValue = "Skipped"
        } else {
            fire = stopper
        }
        gate.lock.unlock()
        fire?.fire()
        gate.touch()
    }

    /// A failed piece of a job not yet closed goes back in line.
    public func retry() {
        gate.lock.lock()
        guard stateValue == .failed && !gate.closed else {
            gate.lock.unlock()
            return
        }
        again = true
        stopAskedValue = false
        stateValue = .waiting
        noteValue = ""
        gate.lock.unlock()
        gate.touch()
    }

    var stopAsked: Bool {
        gate.lock.lock()
        defer { gate.lock.unlock() }
        return stopAskedValue
    }

    func begin(_ source: PieceStop) -> Bool {
        gate.lock.lock()
        guard stateValue == .waiting else {
            gate.lock.unlock()
            return false
        }
        again = false
        stopper = source
        stateValue = .running
        noteValue = ""
        gate.lock.unlock()
        gate.touch()
        return true
    }

    func end(_ state: Step, _ note: String) {
        gate.lock.lock()
        stopper = nil
        stateValue = state
        noteValue = note
        gate.lock.unlock()
        gate.touch()
    }

    func takeRetry() -> Bool {
        gate.lock.lock()
        defer { gate.lock.unlock() }
        guard again else { return false }
        again = false
        return stateValue == .waiting
    }
}

/// The pieces a running job has reported. The app sets `current` around a job, so engine code adds
/// pieces without passing anything through; with no job the pieces are kept privately and still work.
public final class Pieces: @unchecked Sendable {
    /// The pieces of the job running on this flow of work, if the app is watching.
    @TaskLocal public static var current: Pieces?

    let gate = PiecesGate()
    private var list: [Piece] = []

    public init() {}

    /// Called from any thread whenever a piece is added or changes.
    public var onChange: (@Sendable () -> Void)? {
        get {
            gate.lock.lock()
            defer { gate.lock.unlock() }
            return gate.changed
        }
        set {
            gate.lock.lock()
            gate.changed = newValue
            gate.lock.unlock()
        }
    }

    /// The job has ended: nothing more can be retried.
    public var closed: Bool {
        gate.lock.lock()
        defer { gate.lock.unlock() }
        return gate.closed
    }

    public var all: [Piece] {
        gate.lock.lock()
        defer { gate.lock.unlock() }
        return list
    }

    /// The job has ended: anything still live is stopped and nothing can be retried.
    public func close() {
        gate.lock.lock()
        gate.closed = true
        gate.lock.unlock()
        for p in all where p.live { p.end(.stopped, "Stopped") }
        gate.touch()
    }

    func add(_ name: String) -> Piece {
        let p = Piece(gate, name)
        gate.lock.lock()
        list.append(p)
        gate.lock.unlock()
        gate.touch()
        return p
    }

    /// Runs `body` for each item as its own piece, in order (ui.md 4.5.3). A piece that is stopped
    /// is skipped and the rest carry on. An error that `when` accepts (all, by default) fails only
    /// that piece: `failed` records it and gives the note shown. Failed pieces put back in line run
    /// again at the end. Stopping the whole job (cancelling the calling task) throws as usual.
    ///
    /// Each piece's body runs in its own task (so it can be stopped alone), linked to the caller's
    /// cancellation and carrying its task-local values.
    public static func each<T: Sendable>(
        _ items: [T],
        name: (T) -> String,
        body: @escaping @Sendable (T) async throws -> String,
        failed: (T, Error) throws -> String,
        when: ((Error) -> Bool)? = nil,
        isolation: isolated (any _Concurrency.Actor)? = #isolation
    ) async throws {
        let owner = current ?? Pieces()
        let pieces = items.map { owner.add(name($0)) }
        var line = Array(items.indices)
        while !line.isEmpty {
            for i in line {
                try Task.checkCancellation()
                let piece = pieces[i]
                let item = items[i]
                let stop = PieceStop()
                if !piece.begin(stop) { continue }
                let child = Task<String, Error> { try await body(item) }
                stop.attach { child.cancel() }
                do {
                    let note = try await withTaskCancellationHandler {
                        try await child.value
                    } onCancel: {
                        child.cancel()
                    }
                    piece.end(.done, note)
                } catch {
                    let jobStopped = Task.isCancelled
                    let asked = piece.stopAsked
                    if !jobStopped && asked {
                        piece.end(.stopped, "Stopped")
                    } else if !jobStopped && (when?(error) ?? true) {
                        let note: String
                        do {
                            note = try failed(item, error)
                        } catch let recording {
                            piece.end(.failed, errorMessage(recording))
                            throw recording
                        }
                        piece.end(.failed, note)
                    } else {
                        piece.end(jobStopped ? .stopped : .failed, jobStopped ? "Stopped" : errorMessage(error))
                        throw error
                    }
                }
            }
            line = pieces.indices.filter { pieces[$0].takeRetry() }
        }
    }
}
