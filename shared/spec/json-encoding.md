# JSON text exactly as Windows writes it

Windows writes JSON with `System.Text.Json`'s default encoder. This applies to JSON stored in the database (drafts, case metadata) and to JSON written into prompts (evidence lines, the draft packet). macOS and Linux must produce the same bytes. The table below comes from running .NET 10 on these characters. It is not from memory.

- The output is compact, with no spaces.
- Properties come in the order listed in each spec.
- Integers are plain decimal.

| Character | Written as |
|---|---|
| `"` | `\u0022` |
| `\` | `\\` |
| newline, carriage return, tab, backspace, form feed | `\n` `\r` `\t` `\b` `\f` |
| other control characters (U+0000–U+001F, U+007F) | `\u00XX` |
| `<` `>` `&` `'` `+` `` ` `` | `\u003C` `\u003E` `\u0026` `\u0027` `\u002B` `\u0060` |
| `/` `~` and every other printable ASCII character | unchanged |
| every character above U+007E | `\uXXXX`, using upper-case hex and UTF-16 code units, so emoji become a surrogate pair such as `\uD83D\uDE00` |

Verified with these examples:
- `é` → `\u00E9`
- `—` → `\u2014`
- `“q”` → `\u201Cq\u201D`
- `😀` → `\uD83D\uDE00`

Each app needs one encoder function that follows this table. Use it everywhere JSON is written for the database or for a prompt. JSON written to export files follows `data.md`.
