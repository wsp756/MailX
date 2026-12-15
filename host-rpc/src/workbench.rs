//! Workbench task item commands shared across hosts.

use mailx_core::{AppError, WorkbenchItem};
use serde::Deserialize;
use serde_json::Value;

use crate::{HostRpcContext, parse_args, to_json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpsertArgs {
    item: WorkbenchItem,
}

pub async fn dispatch<C: HostRpcContext>(
    ctx: &C,
    command: &str,
    payload: Value,
) -> Option<Result<Value, AppError>> {
    match command {
        "workbench_list" => Some(
            async {
                to_json(
                    ctx.run_core(move |core| core.workbench_list()).await?,
                )
            }
            .await,
        ),
        "workbench_upsert" => Some(
            async {
                let args: UpsertArgs = parse_args(payload)?;
                let mut item = args.item;
                ctx.run_core(move |core| core.workbench_upsert(&mut item))
                    .await?;
                Ok(Value::Null)
            }
            .await,
        ),
        "workbench_delete" => Some(
            async {
                let id: String = parse_args(payload)?;
                ctx.run_core(move |core| core.workbench_delete(&id))
                    .await?;
                Ok(Value::Null)
            }
            .await,
        ),
        _ => None,
    }
}
