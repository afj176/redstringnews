// checks.md 3h: the pieces of a long job stop, fail and retry on their own (ui.md 4.5.3), offline.
// windows/Checks/Program.cs `PieceChecks()`.
import Foundation
import NewsroomKit

/// A value the pieces' own tasks share with the check, behind a lock.
final class PieceBox<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: T
    init(_ value: T) { self.value = value }
    func with<R>(_ body: (inout T) -> R) -> R {
        lock.lock()
        defer { lock.unlock() }
        return body(&value)
    }
}

func pieceChecks() async throws {
    func show(_ p: Pieces) -> String {
        p.all.map { "\($0.name):\($0.state.rawValue):\($0.note)" }.joined(separator: " | ")
    }

    // 63.1
    let job = Pieces()
    let changes = PieceBox(0)
    job.onChange = { changes.with { $0 += 1 } }
    let failedOnce = PieceBox(false)
    try await Pieces.$current.withValue(job) {
        try await Pieces.each(["a", "b", "c", "d"], name: { $0 }, body: { s in
            await Task.yield()
            switch s {
            case "a":
                job.all[1].stop()
                return "1 new"
            case "c":
                let again = failedOnce.with { was in
                    let before = was
                    was = true
                    return before
                }
                if !again { throw NewsroomError.io("timed out") }
                return "3 new"
            default:
                job.all[2].retry()
                job.all[3].stop()
                try Task.checkCancellation()
                return "never"
            }
        }, failed: { _, e in errorMessage(e) })
    }
    job.close()
    let late = job.all[1].canRetry
    let changed = changes.with { $0 }
    try check(show(job) == "a:Done:1 new | b:Stopped:Skipped | c:Done:3 new | d:Stopped:Stopped" && changed > 0 && !late,
              "A stopped piece is skipped and the rest carry on")

    // 63.2: the whole job's cancellation is the calling task's.
    let whole = Pieces()
    let handle = PieceBox<Task<Void, Error>?>(nil)
    let running = Task {
        while handle.with({ $0 == nil }) { await Task.yield() }
        try await Pieces.$current.withValue(whole) {
            try await Pieces.each(["x", "y"], name: { $0 }, body: { _ in
                await Task.yield()
                handle.with { $0 }?.cancel()
                try Task.checkCancellation()
                return ""
            }, failed: { _, e in errorMessage(e) })
        }
    }
    handle.with { $0 = running }
    var thrown = false
    do {
        try await running.value
    } catch {
        thrown = error is CancellationError
    }
    whole.close()
    let odd = Pieces()
    var rethrown = false
    do {
        try await Pieces.$current.withValue(odd) {
            try await Pieces.each(["z"], name: { $0 }, body: { _ in
                throw NewsroomError.argument("bad")
            }, failed: { _, e in errorMessage(e) }, when: { e in
                if case .io = e as? NewsroomError { return true }
                return false
            })
        }
    } catch {
        rethrown = (error as? NewsroomError) == .argument("bad")
    }
    // The current pieces were only set inside withValue: nothing is left current.
    let cleared = Pieces.current == nil
    try check(thrown && show(whole) == "x:Stopped:Stopped | y:Stopped:Stopped" && rethrown && show(odd) == "z:Failed:bad" && cleared,
              "Stopping the whole job stops every piece")
}
