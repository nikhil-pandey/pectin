# P062 · An interrupted log write could break pctl JSON output

[Tracker](../README.md) / [Fixed](README.md) · Diagnostics · Lab tools · Seen at `e9e3ab8` · Fixed in `af1859b`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

An interrupted [journal](../../../crates/tools-lab/src/logs.rs) write can end immediately after a literal
double quote and closing brace in the message. The writer escapes that quote. `Event::parse` checked only
the last two characters, so it could mistake this fragment for a complete object. With five valid events
and one such fragment, [`pctl logs --json`](../../../crates/tools-lab/README.md#follow-a-boot) printed
six rows. JSON decoding failed on the extra row.

The reader now checks whether the apparent closing quote is escaped. A message that ends with a literal
backslash still has a valid closing quote because the writer doubles the backslash.

On December 27, 2026, the corrected reader on Apple silicon running macOS 27.3 (26C62) preserved all 14 valid
events and skipped 1,065 damaged rows in isolated logs. The checks included rotation and invalid UTF-8.
