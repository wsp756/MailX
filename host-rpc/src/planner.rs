//! Local planner (calendar events & to-dos) commands shared across hosts.
use mailx_core::{AppError, CreatePlannerItemRequest, UpdatePlannerItemRequest};
use serde_json::Value;

use crate::{HostRpcContext, IdArgs, WriteArgs, parse_args, to_json};

pub async fn dispatch<C: HostRpcContext>(
    ctx: &C,
    command: &str,
    payload: Value,
) -> Option<Result<Value, AppError>> {
    match command {
        "planner_list" => Some(
            async { to_json(ctx.run_core(move |core| core.list_planner_items()).await?) }.await,
        ),
        "planner_create" => Some(
            async {
                let args: WriteArgs<CreatePlannerItemRequest> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.create_planner_item(&args.request))
                        .await?,
                )
            }
            .await,
        ),
        "planner_update" => Some(
            async {
                let args: WriteArgs<UpdatePlannerItemRequest> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.update_planner_item(&args.request))
                        .await?,
                )
            }
            .await,
        ),
        "planner_delete" => Some(
            async {
                let args: IdArgs = parse_args(payload)?;
                ctx.run_core(move |core| core.delete_planner_item(&args.id))
                    .await?;
                Ok(Value::Null)
            }
            .await,
        ),
        _ => None,
    }
}
