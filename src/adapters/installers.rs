//! Read the reviewed collection shipped with McpWiz. No workspace or network access.
use schemars::JsonSchema;
use serde::Serialize;

const TABLE: &str = include_str!("../../docs/installers.tsv");

#[derive(Serialize, JsonSchema)]
pub(super) struct Collection {
    snapshot: &'static str,
    /// The catalog does not establish that any package is present on the host.
    packages: Vec<Installer>,
}

#[derive(Serialize, JsonSchema)]
struct Installer {
    release: &'static str,
    channel: &'static str,
    /// App installs the given release. Pages contains offline resources.
    /// Setup launches the original StartWiz picker and can download other versions.
    kind: &'static str,
    targets: Vec<&'static str>,
    /// Basename in the versioned collection. Pass only a workspace path to exewiz_inspect.
    file: &'static str,
    bytes: u64,
    sha256: &'static str,
    /// The original upstream release may not contain the repackaged EWZ.
    source_release: &'static str,
    /// True for original setup downloads. All other rows are review candidates.
    published_setup: bool,
}

pub(super) fn for_project(name: &str) -> Result<Collection, String> {
    let mut packages = Vec::new();
    for row in TABLE.lines().skip(1) {
        let mut fields = row.split('\t');
        if fields.next() != Some(name) {
            continue;
        }
        let [
            release,
            channel,
            _,
            kind,
            targets,
            file,
            bytes,
            sha256,
            source_release,
        ] = fields
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "Invalid installer row")?;
        packages.push(Installer {
            release,
            channel,
            kind,
            targets: targets.split(',').collect(),
            file,
            bytes: bytes.parse().map_err(|_| "Invalid installer size")?,
            sha256,
            source_release,
            published_setup: kind == "Setup",
        });
    }
    Ok(Collection {
        snapshot: "2026-12-21",
        packages,
    })
}
