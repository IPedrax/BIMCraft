# RFC: Typed JSON `inputSchema` & Structured Command Errors (Roadmap Section 4)

- **Target track**: `ROADMAP.md` Section 4 ("JSON Schema for every command's params" & "Structured errors: a code, a field path and a suggestion, not only text")
- **Status**: Draft RFC / Community proposal
- **License**: MIT OR Apache-2.0

## 1. Motivation

Today, `bimcraft-cli` exposes 18 top-level MCP tools (such as `execute`, `script`, `query_elements`, `schedule`, `render`) plus `list_commands`, which returns each of the 323 core commands along with a human-oriented parameter signature string (e.g. `{points, height?, ...}`).

For LLM tool callers and IDE automation clients:
1. Calling `execute(command, params)` currently requires inferring parameter types, enum choices, units (mm vs m²), and nested object structures from free-text `params` hints.
2. When validation fails (e.g. `bad(c, ...)` or an unexpected key in `only(...)`), errors return as plain strings rather than machine-actionable `{code, field, suggestion}`.

## 2. Proposal A — JSON Schema per Command in `catalog()` / `list_commands`

### Option 1 (Additive field on `list_commands`, zero breaking change)

Keep `execute(command, params)` intact so existing 18-tool clients do not hit tool-count limits in strict MCP hosts, while adding an optional `inputSchema` object (JSON Schema Draft 2020-12) to each entry returned by `list_commands`:

```json
{
  "id": "clash",
  "label": "Clash Detection",
  "aliases": [],
  "menu": "Manage > Coordination",
  "params": "{a, b, links?, exclude?}",
  "inputSchema": {
    "type": "object",
    "additionalProperties": false,
    "required": ["a", "b"],
    "properties": {
      "a": {
        "type": "array",
        "minItems": 1,
        "maxItems": 64,
        "items": { "type": "string" },
        "description": "Category names for side A (e.g. [\"beam\", \"wall\"])"
      },
      "b": {
        "type": "array",
        "minItems": 1,
        "maxItems": 64,
        "items": { "type": "string" },
        "description": "Category names for side B (e.g. [\"pipe\", \"duct\"])"
      },
      "links": {
        "type": "boolean",
        "default": false,
        "description": "Include linked BIMCraft/IFC models (one level)"
      },
      "exclude": {
        "type": "array",
        "items": { "type": "string" },
        "description": "Link names or paths to exclude when links is true"
      }
    }
  }
}
```

### Implementation Path in Rust

1. Derive `schemars::JsonSchema` (or a small dependency-free internal `ParamSchema` derive/builder to respect binary size & license constraints) on typed command argument structs (`ClashArgs`, `TakeoffArgs`, `WallArgs`, `PipeArgs`, `BeamArgs`, etc.).
2. Expose `list_commands` parameter `include_schema: bool` (or emit `inputSchema` unconditionally if compact) so callers receive machine-checkable schemas without changing `tools/list`.
3. Optionally validate MCP `execute` inputs against the registered `Schema` before command execution so unknown keys (`only(...)`) produce consistent field paths.

## 3. Proposal B — Structured Error Payloads (Backward-Compatible)

Preserve the existing human-readable error message (`message` / JSON-RPC `error.message` / MCP `isError: true` text) while attaching structured metadata in JSON-RPC `error.data` (or a companion JSON block):

```json
{
  "code": "INVALID_PARAM_VALUE",
  "command": "clash",
  "field": "a",
  "message": "clash: each side needs one to 64 category names",
  "suggestion": "Pass at least one valid element category, e.g. [\"beam\"]. Call list_commands or inspect_model for categories."
}
```

### Suggested Canonical Error Codes

| Code | Meaning | Example |
|---|---|---|
| `UNKNOWN_COMMAND` | Unrecognized command ID | Typo in `execute.command` |
| `UNKNOWN_FIELD` | Parameter key rejected by `only(...)` | Passing `width` instead of `thickness` |
| `MISSING_REQUIRED` | Required parameter missing | `clash` missing `b` |
| `INVALID_TYPE` | JSON type mismatch | String passed where length (mm) expected |
| `OUT_OF_RANGE` | Finite domain / geometric limit | Negative length or > `MAX_HITS` clashes |
| `READ_ONLY_BLOCKED` | Mutation attempted under `--read-only` | `wall` or overwriting `open` path |
| `UNSAVED_PROJECT` | Replace attempted with unsaved changes | `new` without `discard_current: true` |

## 4. Expected Benefits

- **First-call accuracy for AI agents**: eliminates trial-and-error parameter guessing on complex commands (`takeoff`, `reinforce`, `stair`, `slab`, `clash_export`).
- **Deterministic self-healing**: agents can programmatically inspect `error.data.field` and `error.data.suggestion` without regex-parsing English error strings.
- **Preserves BIMCraft's compact 18-tool MCP surface**: compatible with Claude Desktop, Cursor, Codex CLI, and generic MCP clients without hitting tool-count ceilings.
