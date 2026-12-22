# Model extension points

## Read physical framing pieces

The `framing` command accepts an optional boolean `include_plies`. When set to true it adds a `pieces` array to the normal result. Omitting it or passing false keeps the original response. Other values are rejected.

```json
{"command":"framing","params":{"id":100002,"include_plies":true}}
```

Each row describes one physical ply. Use the parent member's `key` and the zero-based `ply` within the current host and snapshot. The eight `corners` are model-space XYZ triples in millimetres. A caller can use the same coordinates for a rotated wall and a sloping roof. The query creates no elements, persistent IDs or history entries.

## Prefill desktop plugin forms

A command opened from the desktop ribbon or command search can request initial values for string fields.

```json
{
  "type": "object",
  "properties": {
    "target": {"type": "string", "x-bimcraft": {"prefill": "selected_element_id"}},
    "member": {"type": "string", "x-bimcraft": {"prefill": "selected_framing_key"}}
  }
}
```

The desktop takes a snapshot each time the command opens. The element field takes the ID of the single selected element. The member field takes the key of a picked framing member belonging to that element. If the selection is missing or ambiguous, the relevant fields are cleared. Other cached form values are retained.

The user can change these values before running the command. Validate the submitted ID and member against the current document. Headless callers pass these values explicitly. The existing WASM guest ABI is unchanged.

## Optional native model provider

This experimental source interface targets builders who need derived geometry, editing and picking to stay in sync with ordinary host commands. A provider runs with the application's full privileges. Use reviewed source only. Never set the provider path from a model, project folder or downloaded document.

Build the desktop and CLI with `BIMCRAFT_MODEL_PROVIDER` unset for the standard configuration. To select a provider, set the variable to the absolute path of a trusted source directory. The directory must contain a `provider.version` file with the marker `model-provider/1` and the source files listed below. The build rejects relative paths, missing markers and unsupported versions. The marker checks the source contract. It does not authenticate the provider.

```sh
BIMCRAFT_MODEL_PROVIDER=/absolute/path/to/provider cargo build --locked -p bimcraft -p bimcraft-cli
```

Cargo tracks the environment, marker and included Rust sources. A build accepts one provider. Switching providers or updating native code requires rebuilding. Keep separate target directories for configurations that need to coexist.

### Source entry points in the selected directory

| Rust file | Role |
| --- | --- |
| `commands.rs` | Additional entries in the command registry. Dispatch uses the ordinary permissions and history. |
| `model.rs` | Rule data, preset list, optional presets on new projects, wall intersections, member positions, physical plies, roof rules and optional production reports. |
| `editing.rs` | Member data, validation and optional handling of member commands. Returning `None` hands the command to the built-in handler. |
| `cache.rs`, `dependencies.rs` | Derived state, explicit cache reset and invalidation of related elements. |
| `meshes.rs` | Replacement or additional geometry for walls, roofs and individual elements. Ordinary elements keep native rendering. |
| `desktop.rs` | Optional script store and recovery directory. |
| `desktop_ui.rs` | Provider state, ribbon and panel, property fields, selection, multi-selection and view commands. |
| `picking.rs` | Hit testing, geometry, movement and property editing of individual members. |
| `planes.rs` | Optional roof plane selection, handles, live preview and commit. |
| `tests_framing_members.rs`, `tests_pyaddins.rs` | Provider-specific editor tests, compiled in test builds only. |

The host includes the provider source in the modules that own these operations. The Rust compiler checks signatures and borrows against the selected host revision. Providers can use internal types, so compatibility with later revisions requires validation. These entry points are experimental and do not provide a stable binary ABI.

Keep draw and pick operations read-only with respect to the document. Use the normal command and transaction paths for writes, and invalidate related geometry when a member or its support changes.

### Files and recovery

The project reader refuses a file when it would discard unknown data under framing type definitions or member edits. This avoids silently changing member geometry on the next save. Unrelated unknown fields retain the existing tolerant behaviour. Older hosts may still omit provider data. Keep originals and test conversions on copies. Other provider data, such as opaque element parameters, may require its own versioning and migration.

Native builds use a provider recovery directory. The standard desktop updater is disabled for these builds because replacing the executable would also remove the compiled provider.

### Verification

```sh
rustc --edition 2024 --test build-support/model_provider.rs -o provider-check
./provider-check
cargo test --locked -p bimcraft-core --test framing_plies
cargo test --locked -p bimcraft-ui-egui --lib plugin_form::
```

Test both configurations when a provider is available. Include undo and redo, opening and resaving ordinary documents, editing derived members, moving their hosts or supports and checking selection after geometry changes.
