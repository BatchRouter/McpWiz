# McpWiz tool reference

The client discovers tools and their JSON schemas through MCP `tools/list`. Install the corresponding [Wiz executables](install.md#install-the-wiz-tools) for the tools you plan to call. The [client settings](clients.md) control which write, HTTP and desktop tools appear.

## Find an operation

In McpWiz 0.4.0, `wiz_status.projects` and `wiz_guide` include the same `operations` list for each project. Match the tool name to its schema in `tools/list`. An operation with `configured: true` runs inside McpWiz or has an executable at startup. The first call can still fail if the executable changes or the backend version is incompatible.

CoreWiz, DesignWiz and DocWiz have `guide_only: true`. For other projects an empty list means the current platform or permissions hide their operations. For example, TaskWiz requires `--allow-process-list`. McpWiz can read saved BenchWiz reports and preview CopyWiz syncs even when those executables are missing.

## Look up an EWZ installer

In McpWiz 0.4.0, call `wiz_guide` with `{"project":"SearchWiz","include_installers":true}`. The optional `installers` result contains the snapshot date and that project's `packages`. Leave the option out for the usual guide. The server reads this inventory from its binary. The lookup works offline, requires no installed backend and makes no changes.

The [21 December 2026 inventory](installers.tsv) comes from the [CoreWiz collection builder](https://github.com/BatchRouter/CoreWiz/tree/b9b13f230340112d6d13930b71ea4bb2deb8dd27/scripts/ewz). It covers 136 releases across 20 projects. It records reviewed files independently of what's installed on the current machine.

1. Select the requested release and check its channel and target. `App` contains that version's program. `Pages` opens offline resources. `Setup` launches a StartWiz picker that may download software.
2. Use `file` as the basename within the collection. `source_release` points to the original release. Only the three rows with `published_setup: true` identify original setup attachments. Other files are review candidates.
3. If the file is in the allowed workspace, call `exewiz_inspect` with its relative path. Compare the returned digest with `sha256` and check its version and targets. Use `exewiz_test` to validate extraction. A digest match alone cannot establish trust or runtime compatibility.

To refresh the inventory, rebuild the full collection with `--check-upstream`, verify the output and copy its `installers.tsv` here. Review changes to all release identities and update the snapshot date and protocol tests together.

## Read-only tools

| Tool | Arguments | Result |
| --- | --- | --- |
| `wiz_status` | `{}` | Write and desktop settings, the number of approved API URLs, available MCP tool names and a `projects` object with backend availability, command names and project links. |
| `wiz_guide` | `project` (case-insensitive Wiz project name) and optional `include_installers` (boolean) | Official project links and guidance for 20 Wiz projects, including documentation and design resources. |
| `exewiz_inspect` | `path` (workspace-relative .ewz or .ewiz file) | Verify the package without launching it. Returns its format, ID, name, version, mode, targets, signing key and digest. Verify publisher identity separately. |
| `exewiz_test` | `path` (workspace-relative .ewz or .ewiz file) | ExeWiz verifies the package and extracts each target into temporary storage. On success, `ok` is true, `executed` is false and `report` contains inspection data in `info` and one row per target in `results` with `target`, `entry`, `files` and `bytes`. Check actual launches on the target OS separately. |
| `startwiz_plan` | `tools` (optional array of up to 14 Wiz product names, such as `["CopyWiz"]`. Omit or pass `[]` for all compatible tools.) | A `plan` string from the local StartWiz dry-run. It reports compatible installation choices. This requires the legacy standalone CLI. Check the [StartWiz directory](https://batchrouter.github.io/StartWiz/#downloads) for current versions. |
| `spacewiz_scan` | `path` (optional directory, default `.`), `threads` (optional integer, 1–64, chosen by SpaceWiz when omitted) | Apparent bytes, file and directory counts, skipped links and mounts, scan times and error totals. Check `complete` and any `diagnostics` before using totals from a partial scan. |
| `searchwiz_search` | `query` (nonblank string, 1–1024 characters), `path` (optional directory, default `.`), `limit` (optional integer, 1–200, default 100), `kind` (optional `"file"` or `"folder"`) | The indexed path and query, `indexed_entries` and `skipped` counts, and a `results` array of `{path, kind}` matches. Result kinds are `file` and `directory`. If `candidate_limit_reached` is true, more matches may exist. |
| `grepwiz_search` | `pattern` (1–1024 characters), `path` (optional file or directory, default `.`), `literal` (default `true`), `ignore_case` (default `false`), `limit` (1–100, default 30) | Workspace-relative paths, line numbers and matching text. Set `literal: false` for a Rust regular expression. Check `limit_reached`, `skipped_matches` and each row's `text_truncated`. Links are not followed. GrepWiz's regular ignore and hidden-file rules apply. |
| `hashwiz_hash` | `paths` (1–32 regular files, up to 512 MiB combined), `algorithm` (`"blake3"` by default, or `"sha256"`) | The digest, size and workspace-relative path for each distinct file. |
| `watchwiz_watch` | `path` (optional directory, default `.`), `timeout_ms` (100–5000, default 1000), `max_events` (1–100, default 20), `recursive` (default `false`) | Live events with workspace-relative paths until the capture interval or event limit is reached. An empty list means no event was captured. |
| `copywiz_sync_preview` | `source` and `destination` (two existing, separate directories), `verify` (optional boolean, default `true`) | A dry-run plan for additive sync, including files to copy or update, unchanged files and directories to create. The `preview_source: "mcpwiz"` plan works without the CopyWiz CLI and leaves both directories intact. |
| `zipwiz_list` | `archive` (existing archive file) | The archive path and `entries` with `name`, `size`, `is_dir` and `modified_unix_seconds` when available. |
| `zipwiz_test` | `archive` (existing archive file) | The archive path and `verified: true` on success. A failed integrity check is a tool error. |
| `diskwiz_plan` | `image_size_bytes` (at least 2 MiB and a multiple of 512), `operations` (up to 128 edits) | Geometry and free extents for a hypothetical blank GPT image after applying the edits to the plan. See [the example](#plan-a-hypothetical-gpt-image). |
| `benchwiz_read_report` | `path` (a saved BenchWiz JSON report, up to 2 MiB) | The workspace-relative path and the recorded measurements from a complete schema-version-1 report. If the file fails JSON decoding, the error gives the line and column without quoting the rejected value. |

SearchWiz builds a fresh temporary index for each search. It matches filenames and folder names within the requested subtree and returns workspace-relative paths for ordinary files and directories. On SearchWiz versions without native kind filtering, McpWiz applies the kind filter to at most 200 candidates. Use a smaller subtree to reduce indexing time. McpWiz leaves your existing SearchWiz indexes alone.

The sync preview compares at most 100,000 source entries. It compares equal-size files by content by default, using up to 512 MiB of comparison input. It plans an update whenever equality is unverified. Setting `verify: false` marks existing destination files for update without reading their content.

## Write tools

Supply a new destination whose parent directory already exists. The copy and archive creation destinations must be outside their source trees.

| Tool | Arguments | Result |
| --- | --- | --- |
| `copywiz_copy` | `source` (existing file or directory), `destination` (new path), `verify` (optional boolean, default `true`) | Source and destination paths, `verified` and a `summary` with the CopyWiz counts. Verification checks copied contents with BLAKE3. |
| `zipwiz_create` | `archive` (new archive path with an extension that selects a built-in format), `inputs` (array of 1–64 file or directory paths), `preset` (optional: `quick`, `standard` default, or `maximum`) | The new archive path and `created: true` on success. |
| `zipwiz_extract` | `archive` (existing archive file), `destination` (new directory path) | The archive and destination paths and `extracted: true` on success. |
| `benchwiz_io` | `size_mib` (1–64, default 8), `repeat` (1–10, default 3), `warmup` (0–3, default 1) | Timing samples and statistics for synced sequential writes and immediately cached reads in the server's private temporary directory. The tool measures the filesystem holding that directory. |

Use unencrypted archives in ZipWiz's built-in formats. Common choices are `.zwz`, `.zip`, `.7z` and `.tar.gz`. McpWiz excludes formats that require external helpers, such as RAR. Compression presets apply to formats with tunable compression. [ZipWiz format reference](https://github.com/BatchRouter/ZipWiz/blob/main/docs/formats.md)

For a quick temporary-file measurement, call `benchwiz_io` with `{"size_mib":1,"repeat":1,"warmup":0}`.

## HTTP tool

`apiwiz_get` appears when the operator adds at least one [approved URL](clients.md#enable-http-get-for-specific-urls). Pass the exact URL string as `{"url":"http://127.0.0.1:8080/health"}` if that endpoint is configured. The tool returns the HTTP status, elapsed time, body length, truncation status and a text preview of up to 64 KiB of response bytes. The fixed GET operation accepts no custom headers or request body and does not follow redirects.

## Process activity

When the operator enables `--allow-process-list`, `taskwiz_list` returns host CPU and memory totals and up to 50 processes ordered by CPU use. Pass `{"limit": 5, "demo": true}` for simulated data. The default is ten live rows. Rows contain the name, CPU percentage, resident bytes and read and write rates. Process paths and termination controls are excluded. Names can reveal activity outside the workspace.

## Windows desktop tools

These launchers require Windows and `--allow-desktop`. Use the ordinary portable app executables from the corresponding previews. A launch opens a user window under your Windows account.

| Tool | Arguments | Behavior |
| --- | --- | --- |
| `filewiz_open` | `path` (optional workspace-relative directory, default `.`) | Open that directory in FileWiz. |
| `keywiz_open` | `{}` | Open the KeyWiz shortcut editor. |
| `shellwiz_preview` | `{}` | Open the ShellWiz preview. Setup is a separate manual action. |

Use the app windows for further interaction. [Desktop launch settings and scope](clients.md#enable-desktop-launchers-on-windows)

## Plan a hypothetical GPT image

Pass byte offsets and sizes in multiples of the 512-byte logical sector size. A create operation takes `start_bytes`, `size_bytes` and `name`. Its ID is `planned-N`, where `N` is the operation's one-based position. Resize takes `partition_id` and `size_bytes`. Delete takes `partition_id`. These edits apply only to the plan. The tool takes no disk or image path.

```json
{
  "image_size_bytes": 33554432,
  "operations": [
    { "kind": "create", "start_bytes": 1048576, "size_bytes": 8388608, "name": "Data" },
    { "kind": "resize", "partition_id": "planned-1", "size_bytes": 9437184 }
  ]
}
```

## Example workflow

With the required backends installed, create the following sample under the configured workspace. Put any test text in `meeting-notes.txt`.

```text
workspace/
  notes/
    meeting-notes.txt
```

In read-only mode ask “Use McpWiz to scan `notes` and find `meeting-notes`.” These two calls report the apparent size and the matching workspace-relative path.

| Tool | Arguments |
| --- | --- |
| `spacewiz_scan` | `{"path":"notes"}` |
| `searchwiz_search` | `{"query":"meeting-notes","path":"notes","limit":5}` |

The search result contains the entry `{"path":"notes/meeting-notes.txt","kind":"file"}`.

In a write-enabled session for the same demo workspace, ask “Copy `notes` to `notes-copy` with verification. Pack the copy into `notes.zip`, verify the archive, and extract it to `restored`.” The following call sequence uses new destinations.

| Tool | Arguments |
| --- | --- |
| `copywiz_copy` | `{"source":"notes","destination":"notes-copy","verify":true}` |
| `zipwiz_create` | `{"archive":"notes.zip","inputs":["notes-copy"]}` |
| `zipwiz_list` | `{"archive":"notes.zip"}` |
| `zipwiz_test` | `{"archive":"notes.zip"}` |
| `zipwiz_extract` | `{"archive":"notes.zip","destination":"restored"}` |

Open the restored file and compare it with the original. To repeat the workflow, use a fresh demo folder or choose new destination names. [Client setup](clients.md) · [Path and operation limits](design.md)

## Errors and bounds

Use paths such as `notes/meeting-notes.txt` or `.` inside the configured root. Tool inputs reject absolute paths, parent traversal components and unsafe filesystem entries. Copy and archive creation also check their input trees for links and special files. Keep the workspace stable while a call is running.

Successful results carry a structured object and a JSON text fallback. Path, argument and native backend errors return a message with `isError` set. A call to an unknown or disabled tool produces an invalid-parameters error. Use `wiz_status` when an error says a backend is unavailable. Restart the client after installing the missing CLI or adding an executable override.
