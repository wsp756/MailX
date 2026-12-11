//! Local address-book commands shared across hosts.
use mailx_core::{
    AppError, CreateMailContactRequest, UpdateMailContactRequest, UpsertMailContactRequest,
};
use serde_json::Value;

use crate::{AccountIdArgs, HostRpcContext, IdArgs, WriteArgs, parse_args, to_json};

pub async fn dispatch<C: HostRpcContext>(
    ctx: &C,
    command: &str,
    payload: Value,
) -> Option<Result<Value, AppError>> {
    match command {
        "address_book_list" => Some(
            async {
                let args: AccountIdArgs = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.list_mail_contacts(&args.account_id))
                        .await?,
                )
            }
            .await,
        ),
        "address_book_create" => Some(
            async {
                let args: WriteArgs<CreateMailContactRequest> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.create_mail_contact(&args.request))
                        .await?,
                )
            }
            .await,
        ),
        "address_book_update" => Some(
            async {
                let args: WriteArgs<UpdateMailContactRequest> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.update_mail_contact(&args.request))
                        .await?,
                )
            }
            .await,
        ),
        "address_book_delete" => Some(
            async {
                let args: IdArgs = parse_args(payload)?;
                ctx.run_core(move |core| core.delete_mail_contact(&args.id))
                    .await?;
                Ok(Value::Null)
            }
            .await,
        ),
        "address_book_upsert" => Some(
            async {
                let args: WriteArgs<UpsertMailContactRequest> = parse_args(payload)?;
                to_json(
                    ctx.run_core(move |core| core.upsert_mail_contact(&args.request))
                        .await?,
                )
            }
            .await,
        ),
        _ => None,
    }
}
