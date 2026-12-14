# McpWiz tool reference

The client discovers tools and their JSON schemas through MCP `tools/list`. McpWiz lists all read-only tools at startup. The copy, create and extract tools appear when the process starts with `--allow-write`. Install the corresponding [Wiz executables](install.md#install-the-wiz-tools) for the tools you plan to call.

## Read-only tools

| Tool | Arguments | Result |
| --- | --- | --- |
| `wiz_status` | `{}` | `allow_write` and a `projects` object with backend availability, command names, executable override flags and project links. The StartWiz entry links to the installer catalog and the CoreWiz entry links to library and research material. |
| `spacewiz_scan` | `path` (optional directory, default `.`), `threads` (optional integer, 1–64, chosen by SpaceWiz when omitted) | Apparent bytes, file and directory counts, skipped links and mounts, scan times and error totals. Check `complete` and any `diagnostics` before using totals from a partial scan. |
| `searchwiz_search` | `query` (nonblank string, 1–1024 characters), `path` (optional directory, default `.`), `limit` (optional integer, 1–200, default 100) | The indexed path and query, `indexed_entries` and `skipped` counts, and a `results` array of `{path, kind}` matches. Kinds are `file` and `directory`. |
| `zipwiz_list` | `archive` (existing archive file) | The archive path and `entries` with `name`, `size`, `is_dir` and `modified_unix_seconds` when available. |
| `zipwiz_test` | `archive` (existing archive file) | The archive path and `verified: true` on success. A failed integrity check is a tool error. |

SearchWiz builds a fresh temporary index for each search. It matches filenames and folder names within the requested subtree and returns workspace-relative paths for ordinary files and directories. Use a smaller subtree to reduce indexing time. McpWiz leaves your existing SearchWiz indexes alone.

Development builds of McpWiz accept an optional `kind` on `searchwiz_search`. Use `"file"` for files or `"folder"` for folders, for example `{"query":"notes","kind":"folder","limit":5}`. SearchWiz applies the kind before the result limit. Folder matches retain `"kind":"directory"` in the response. This option requires a SearchWiz CLI with `srw search --kind` support. With SearchWiz 0.4.0, omit `kind` to search files and folders.

## Read-only tools in development builds

The version built from source adds these tools to `tools/list` when their capabilities are available. See `wiz_status` for backend availability and CopyWiz preview support. Reading a BenchWiz report only requires the saved file.

| Tool | Arguments | Result |
| --- | --- | --- |
| `grepwiz_search` | `pattern` (1–1,024 characters), `path` (existing file or directory, default `.`), `literal` and `ignore_case` (default `false`), `context` (lines per side, 0–5, default 0), `limit` (matching lines, 1–100, default 50) | Match, context and error records. Match ranges are zero-based UTF-8 byte offsets, or offsets in the decoded `bytes_base64` payload when present. Check `limit_reached` and `had_errors` before using the results as an exhaustive list. |
| `hashwiz_hash` | `paths` (1–16 existing files), `algorithm` (`blake3` by default, or `sha256`) | The algorithm and file paths, sizes and digests. |
| `watchwiz_watch` | `path` (existing directory, default `.`), `duration_ms` (100–5,000, default 1,000), `limit` (events, 1–100, default 20) | Filesystem events for the watched directory and direct children during this call. Event paths are workspace-relative. |
| `benchwiz_read_report` | `path` (existing BenchWiz JSON report, schema version 1, up to 2 MiB) | The saved measurements, including samples, statistics and available comparison ratios. |
| `copywiz_sync_preview` | `source` and `destination` (existing, separate directories), `verify` (optional boolean, default `true`) | Planned file and directory counts for additive sync. Both directories stay intact. |

## Write tools

Supply a new destination whose parent directory already exists. The copy and archive creation destinations must be outside their source trees.

| Tool | Arguments | Result |
| --- | --- | --- |
| `copywiz_copy` | `source` (existing file or directory), `destination` (new path), `verify` (optional boolean, default `true`) | Source and destination paths, `verified` and a `summary` with the CopyWiz counts. Verification checks copied contents with BLAKE3. |
| `zipwiz_create` | `archive` (new archive path with an extension that selects a built-in format), `inputs` (array of 1–64 file or directory paths), `preset` (optional: `quick`, `standard` default, or `maximum`) | The new archive path and `created: true` on success. |
| `zipwiz_extract` | `archive` (existing archive file), `destination` (new directory path) | The archive and destination paths and `extracted: true` on success. |

Use unencrypted archives in ZipWiz's built-in formats. Common choices are `.zwz`, `.zip`, `.7z` and `.tar.gz`. McpWiz excludes formats that require external helpers, such as RAR. Compression presets apply to formats with tunable compression. [ZipWiz format reference](https://github.com/BatchRouter/ZipWiz/blob/main/docs/formats.md)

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
