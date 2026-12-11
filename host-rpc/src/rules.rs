//! Local automatic mail rule commands shared across hosts.
use mailx_core::{
    AppError, ApplyRulesToHistoryRequest, CreateMailRuleRequest, ReorderMailRulesRequest,
    SetMailRuleEnabledRequest, UpdateMailRuleRequest,
};
use serde_json::Value;

use crate::{AccountIdArgs, HostRpcContext, IdArgs, WriteArgs, parse_args, to_json};

pub async fn dispatch<C: HostRpcContext>(
    ctx: &C,
    command: &str,
    payload: Value,
) -> Option<Result<Value, AppError>> {
    match command {
        "local_rules_list" => Some(
            async {
                let args: AccountIdArgs = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.list_mail_rules(&args.account_id))
                        .await?,
                )
            }
            .await,
        ),
        "local_rules_create" => Some(
            async {
                let args: WriteArgs<CreateMailRuleRequest> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.create_mail_rule(&args.request))
                        .await?,
                )
            }
            .await,
        ),
        "local_rules_update" => Some(
            async {
                let args: WriteArgs<UpdateMailRuleRequest> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.update_mail_rule(&args.request))
                        .await?,
                )
            }
            .await,
        ),
        "local_rules_delete" => Some(
            async {
                let args: IdArgs = parse_args(payload)?;
                ctx.run_core(move |core| core.delete_mail_rule(&args.id))
                    .await?;
                Ok(Value::Null)
            }
            .await,
        ),
        "local_rules_set_enabled" => Some(
            async {
                let args: WriteArgs<SetMailRuleEnabledRequest> = parse_args(payload)?;
                ctx.run_core(move |core| {
                    core.set_mail_rule_enabled(&args.request.id, args.request.enabled)
                })
                .await?;
                Ok(Value::Null)
            }
            .await,
        ),
        "local_rules_reorder" => Some(
            async {
                let args: WriteArgs<ReorderMailRulesRequest> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.reorder_mail_rules(&args.request))
                        .await?,
                )
            }
            .await,
        ),
        "local_rules_apply_history" => Some(
            async {
                let args: WriteArgs<ApplyRulesToHistoryRequest> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| {
                        core.apply_rules_to_history(
                            &args.request.account_id,
                            args.request.direction,
                        )
                    })
                    .await?,
                )
            }
            .await,
        ),
        _ => None,
    }
}
