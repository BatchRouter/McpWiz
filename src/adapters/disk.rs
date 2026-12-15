use std::{ffi::OsString, io::Write};

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::runtime::{Backend, Runtime};

pub(crate) const NAME: &str = "diskwiz_plan";
const MIN_IMAGE_BYTES: u64 = 2 * 1_048_576;
// Keep the maximum size exactly representable in JSON clients using IEEE-754 numbers.
const MAX_IMAGE_BYTES: u64 = (1_u64 << 53) - 512;
const MAX_OPERATIONS: usize = 128;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PlanInput {
    /// Virtual image size, at least 2 MiB and a multiple of 512 bytes.
    #[schemars(range(min = MIN_IMAGE_BYTES, max = MAX_IMAGE_BYTES))]
    image_size_bytes: u64,
    /// Plan edits in order. A created partition gets ID planned-N, where N is its operation number.
    #[serde(default)]
    #[schemars(length(max = 128))]
    operations: Vec<Operation>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    Create {
        start_bytes: u64,
        size_bytes: u64,
        #[schemars(length(max = 36))]
        name: String,
    },
    Delete {
        #[schemars(length(max = 11))]
        partition_id: String,
    },
    Resize {
        #[schemars(length(max = 11))]
        partition_id: String,
        size_bytes: u64,
    },
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
struct PlanResult {
    schema_version: u32,
    target: String,
    original: ImageGeometry,
    projected: ImageGeometry,
    operations: Vec<Operation>,
    free_extents: Vec<Extent>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
struct ImageGeometry {
    id: String,
    name: String,
    size_bytes: u64,
    logical_sector_size: u32,
    table: String,
    read_only: bool,
    partitions: Vec<Partition>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
struct Partition {
    id: String,
    name: String,
    start_bytes: u64,
    size_bytes: u64,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
struct Extent {
    start_bytes: u64,
    size_bytes: u64,
}

pub(crate) fn tool() -> Tool {
    super::tool::<PlanInput, PlanResult>(
        NAME,
        "Plan a blank GPT image",
        "Validate partition edits on a hypothetical blank GPT image with DiskWiz. Returns the projected geometry and free extents. This tool does not read physical disks or create an image.",
        true,
    )
}

pub(crate) async fn run(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let plan: PlanInput = super::input(arguments)?;
    validate(&plan)?;
    if cancel.is_cancelled() {
        return Err("Tool call cancelled.".into());
    }

    // DiskWiz reads JSON operations from a file. Keep the staging directory alive until the
    // backend exits. No workspace data or physical devices are exposed.
    let directory = tempfile::tempdir()
        .map_err(|error| format!("Could not stage an isolated DiskWiz request: {error}"))?;
    let operations = directory.path().join("operations.json");
    let json = serde_json::to_vec(&plan.operations)
        .map_err(|error| format!("Could not encode the planned operations: {error}"))?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&operations)
        .map_err(|error| format!("Could not open the staged DiskWiz request: {error}"))?;
    file.write_all(&json)
        .map_err(|error| format!("Could not write the staged DiskWiz request: {error}"))?;
    drop(file);

    let args: Vec<OsString> = vec![
        "plan".into(),
        "--image-size".into(),
        plan.image_size_bytes.to_string().into(),
        "--operations".into(),
        operations.into_os_string(),
    ];
    let response = runtime.run(Backend::Disk, &args, cancel).await?;
    let result: PlanResult = super::backend_json("DiskWiz", &response.stdout)?;
    if result.schema_version != 1
        || result.target != "image"
        || result.original.size_bytes != plan.image_size_bytes
        || result.projected.size_bytes != plan.image_size_bytes
        || result.operations.len() != plan.operations.len()
    {
        return Err("DiskWiz returned an unexpected GPT image plan.".into());
    }
    super::output(result)
}

fn validate(plan: &PlanInput) -> Result<(), String> {
    let size = plan.image_size_bytes;
    if !(MIN_IMAGE_BYTES..=MAX_IMAGE_BYTES).contains(&size) || !size.is_multiple_of(512) {
        return Err(
            "Use an image size of at least 2 MiB, below 8 PiB and aligned to 512 bytes.".into(),
        );
    }
    if plan.operations.len() > MAX_OPERATIONS {
        return Err("The plan supports up to 128 edits.".into());
    }
    for (index, operation) in plan.operations.iter().enumerate() {
        match operation {
            Operation::Create {
                start_bytes,
                size_bytes,
                name,
            } => {
                if *size_bytes == 0
                    || start_bytes
                        .checked_add(*size_bytes)
                        .is_none_or(|end| end > size)
                    || name.encode_utf16().count() > 36
                    || name.chars().any(char::is_control)
                {
                    return Err("Each new partition needs a positive extent inside the image and a name of at most 36 UTF-16 units without control characters.".into());
                }
            }
            Operation::Resize {
                partition_id,
                size_bytes,
            } => {
                partition_reference(partition_id, index)?;
                if *size_bytes == 0 || *size_bytes > size {
                    return Err("Choose a positive partition size inside the image.".into());
                }
            }
            Operation::Delete { partition_id } => partition_reference(partition_id, index)?,
        }
    }
    Ok(())
}

fn partition_reference(id: &str, prior_operations: usize) -> Result<(), String> {
    let valid = id
        .strip_prefix("planned-")
        .filter(|number| {
            number.len() <= 3
                && !number.starts_with('0')
                && number.bytes().all(|b| b.is_ascii_digit())
        })
        .and_then(|number| number.parse::<usize>().ok())
        .is_some_and(|number| (1..=prior_operations).contains(&number));
    if !valid {
        return Err("Use a partition ID from an earlier edit, such as planned-1.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn allows_image_only_and_checks_operations() {
        let valid = json!({
            "image_size_bytes": 33_554_432,
            "operations": [
                {"kind":"create","start_bytes":1_048_576,"size_bytes":8_388_608,"name":"Data"},
                {"kind":"resize","partition_id":"planned-1","size_bytes":9_437_184}
            ]
        });
        assert!(validate(&super::super::input(valid).unwrap()).is_ok());
        assert!(
            super::super::input::<PlanInput>(
                json!({"image_size_bytes": 33_554_432, "disk":"disk0"})
            )
            .is_err()
        );
        let invalid = json!({
            "image_size_bytes": 33_554_432,
            "operations": [{"kind":"delete","partition_id":"disk0"}]
        });
        assert!(validate(&super::super::input(invalid).unwrap()).is_err());
    }
}
