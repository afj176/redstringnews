// A thin SQLite connection over the compiled-in CSQLite (SQLite 3.54.1 + sqlite-vec 0.1.9),
// binding and reading values the way Microsoft.Data.Sqlite does for the Windows app.
import CSQLite
import Foundation

/// A value bound to a statement parameter (`$p0`, `$p1`, …).
public enum SQLValue: Sendable {
    case int(Int64)
    case double(Double)
    case text(String)
    case blob([UInt8])
    case null
}

/// Anything that can be bound as a parameter.
public protocol SQLBindable { var sqlValue: SQLValue { get } }
extension Int: SQLBindable { public var sqlValue: SQLValue { .int(Int64(self)) } }
extension Int64: SQLBindable { public var sqlValue: SQLValue { .int(self) } }
extension Int32: SQLBindable { public var sqlValue: SQLValue { .int(Int64(self)) } }
extension Bool: SQLBindable { public var sqlValue: SQLValue { .int(self ? 1 : 0) } }
extension Double: SQLBindable { public var sqlValue: SQLValue { .double(self) } }
extension String: SQLBindable { public var sqlValue: SQLValue { .text(self) } }
extension SQLValue: SQLBindable { public var sqlValue: SQLValue { self } }

/// One result row. Reading a NULL gives "" / 0, never a crash.
public struct Row {
    let stmt: OpaquePointer

    public func isNull(_ i: Int32) -> Bool { sqlite3_column_type(stmt, i) == SQLITE_NULL }

    /// How many columns the row has.
    public var columns: Int { Int(sqlite3_column_count(stmt)) }

    public func string(_ i: Int32) -> String {
        guard let p = sqlite3_column_text(stmt, i) else { return "" }
        let n = Int(sqlite3_column_bytes(stmt, i))
        return String(decoding: UnsafeBufferPointer(start: p, count: n), as: UTF8.self)
    }

    public func int64(_ i: Int32) -> Int64 { sqlite3_column_int64(stmt, i) }
    public func int(_ i: Int32) -> Int { Int(sqlite3_column_int64(stmt, i)) }
    public func bool(_ i: Int32) -> Bool { sqlite3_column_int64(stmt, i) != 0 }
    public func double(_ i: Int32) -> Double { sqlite3_column_double(stmt, i) }

    public func blob(_ i: Int32) -> [UInt8]? {
        if isNull(i) { return nil }
        let n = Int(sqlite3_column_bytes(stmt, i))
        guard n > 0, let p = sqlite3_column_blob(stmt, i) else { return [] }
        return Array(UnsafeRawBufferPointer(start: p, count: n).bindMemory(to: UInt8.self))
    }
}

/// One open database file.
final class SQLiteConnection {
    private(set) var db: OpaquePointer?

    init(path: String) throws {
        var handle: OpaquePointer?
        let rc = sqlite3_open_v2(path, &handle, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX, nil)
        if rc != SQLITE_OK {
            let message = handle.map { String(cString: sqlite3_errmsg($0)) } ?? "unable to open database file"
            sqlite3_close(handle)
            throw SQLiteError(code: rc, message: message)
        }
        db = handle
    }

    func close() {
        if let db {
            // Every statement this class prepares is finalized where it ran; statements that
            // virtual tables (FTS5) keep are theirs to finalize when the connection closes.
            sqlite3_close_v2(db)
        }
        db = nil
    }

    deinit { close() }

    private func error(_ rc: Int32) -> SQLiteError {
        SQLiteError(code: rc, message: db.map { String(cString: sqlite3_errmsg($0)) } ?? "database is closed")
    }

    /// Loads the compiled-in sqlite-vec on this connection. True when it registered.
    func loadVec() -> Bool {
        guard let db else { return false }
        var err: UnsafeMutablePointer<CChar>?
        let rc = sqlite3_vec_init(db, &err, nil)
        if let err { sqlite3_free(err) }
        return rc == SQLITE_OK
    }

    private func bind(_ stmt: OpaquePointer, _ values: [SQLValue]) throws {
        let count = sqlite3_bind_parameter_count(stmt)
        for i in 0..<Int(count) {
            let index = Int32(i + 1)
            // Parameters are named $p0, $p1, … as in the C#; bind by name when present.
            var target = index
            if let name = sqlite3_bind_parameter_name(stmt, index) {
                let n = String(cString: name)
                if n.hasPrefix("$p"), let k = Int(n.dropFirst(2)) {
                    guard k < values.count else { throw SQLiteError(code: SQLITE_RANGE, message: "Missing value for parameter \(n).") }
                    target = index
                    try bindOne(stmt, target, values[k])
                    continue
                }
            }
            guard i < values.count else { throw SQLiteError(code: SQLITE_RANGE, message: "Missing value for parameter \(i).") }
            try bindOne(stmt, target, values[i])
        }
    }

    private func bindOne(_ stmt: OpaquePointer, _ i: Int32, _ v: SQLValue) throws {
        let rc: Int32
        switch v {
        case .int(let x): rc = sqlite3_bind_int64(stmt, i, x)
        case .double(let x): rc = sqlite3_bind_double(stmt, i, x)
        case .text(let s): rc = sqlite3_bind_text(stmt, i, s, -1, csqlite_transient())
        case .blob(let b):
            rc = b.withUnsafeBytes { p in
                sqlite3_bind_blob(stmt, i, p.baseAddress, Int32(b.count), csqlite_transient())
            }
        case .null: rc = sqlite3_bind_null(stmt, i)
        }
        if rc != SQLITE_OK { throw error(rc) }
    }

    /// Runs every statement in `sql` (a multi-statement batch is allowed), returning the rows
    /// changed by data-changing statements (`ExecuteNonQuery`). Rows are passed to `row`.
    @discardableResult
    func run(_ sql: String, _ values: [SQLValue], row: ((Row) throws -> Void)? = nil) throws -> Int {
        guard let db else { throw SQLiteError(code: SQLITE_MISUSE, message: "The database is closed.") }
        var changes = 0
        let bytes = Array(sql.utf8CString)
        try bytes.withUnsafeBufferPointer { buffer in
            var tail: UnsafePointer<CChar>? = buffer.baseAddress
            while let start = tail, start.pointee != 0 {
                var stmt: OpaquePointer?
                var next: UnsafePointer<CChar>?
                let rc = sqlite3_prepare_v2(db, start, -1, &stmt, &next)
                if rc != SQLITE_OK { throw error(rc) }
                tail = next
                guard let s = stmt else { continue }  // whitespace or a comment
                defer { sqlite3_finalize(s) }
                try bind(s, values)
                while true {
                    let step = sqlite3_step(s)
                    if step == SQLITE_ROW {
                        if let row { try row(Row(stmt: s)) }
                        continue
                    }
                    if step == SQLITE_DONE { break }
                    throw error(step)
                }
                if sqlite3_stmt_readonly(s) == 0 { changes += Int(sqlite3_changes(db)) }
            }
        }
        return changes
    }

    var lastInsertRowid: Int64 { db.map { sqlite3_last_insert_rowid($0) } ?? 0 }
}
