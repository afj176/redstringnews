// SQLite 3.54.1 and sqlite-vec 0.1.9, compiled in so FTS5 and vector search work the same on
// every Mac (Apple's system SQLite cannot load extensions).
// Sources: https://sqlite.org/2026/sqlite-amalgamation-3540100.zip
//   (SHA-256 0a9c8e34352dad46006aa82836d5383bff9dc6bc9ce5a60553c05aa30e6ad1f9)
// https://github.com/asg017/sqlite-vec/releases/download/v0.1.9/sqlite-vec-0.1.9-amalgamation.tar.gz
//   (SHA-256 3acd67cb4aff080c7050926fd3cf8227905fe5b7ee3829d8ee5024ab1283cf61)
// Everything here is compiled into the package (SQLITE_CORE), also when Swift imports this header:
// without it sqlite-vec.h would pull in the SDK's sqlite3ext.h and Apple's SQLite3 module.
#ifndef SQLITE_CORE
#define SQLITE_CORE 1
#endif
#include "sqlite3.h"
#include "sqlite-vec.h"

// SQLITE_TRANSIENT is a macro Swift cannot import.
static inline void (*csqlite_transient(void))(void *) { return SQLITE_TRANSIENT; }
