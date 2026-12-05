// Red String News core for macOS. Behaviour follows shared/spec/ exactly.
import CSQLite
public enum Probe {
    public static func sqlite() -> String {
        var db: OpaquePointer?
        sqlite3_open(":memory:", &db)
        defer { sqlite3_close(db) }
        sqlite3_vec_init(db, nil, nil)
        var st: OpaquePointer?
        sqlite3_prepare_v2(db, "select sqlite_version(), vec_version(), (select count(*) from pragma_compile_options where compile_options='ENABLE_FTS5')", -1, &st, nil)
        defer { sqlite3_finalize(st) }
        guard sqlite3_step(st) == SQLITE_ROW else { return "fail" }
        return "\(String(cString: sqlite3_column_text(st, 0))) vec \(String(cString: sqlite3_column_text(st, 1))) fts5 \(sqlite3_column_int(st, 2))"
    }
}
