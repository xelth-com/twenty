//! One answer, one model (WP-087, 2.2 and 2.4). An answer is made from the state and the model of one moment, but its rows are read from
//! the live store. So the outermost entry of a request looks at the mark once more before it answers, and makes the answer again when the
//! model has moved. What lies below never looks and never repeats.

use std::fmt::Display;
use std::future::Future;

use crm_store::{read_state_mark, ModelStamp};
use serde_json::{json, Value};
use tracing::{info, warn};

use super::write::MAX_ATTEMPTS;
use super::{Current, StateServing};
use crate::native::{refusal, UNSUPPORTED_CODE};

/// What one making of an answer left in the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wrote {
    Nothing,
    Records,
    /// The store failed where the write may have landed: the answer stands, and is never made again.
    Unclear,
}

/// Why a request has no answer though nothing refused it.
#[derive(Debug)]
pub(crate) enum Unsettled {
    /// Nothing was written.
    Unreadable(String),
    /// Nothing was written.
    Moved,
    /// The request is done. Its answer would mix two models, or could not be read.
    AnswerUnread,
}

impl Unsettled {
    /// The code and the words a client is told.
    pub fn told(&self) -> (&'static str, String) {
        match self {
            Unsettled::Unreadable(why) => (
                UNSUPPORTED_CODE,
                format!("not served natively: {}", unreadable(why)),
            ),
            Unsettled::Moved => (
                "eck_model_moved",
                format!(
                    "the stored state of the workspace moved each time the request was made, {MAX_ATTEMPTS} times; nothing was written"
                ),
            ),
            Unsettled::AnswerUnread => (
                "eck_written_answer_unread",
                "the write was made, its answer could not be read: do not repeat it".to_owned(),
            ),
        }
    }

    pub fn refusal(&self) -> Value {
        if let Unsettled::Unreadable(why) = self {
            return refusal(&unreadable(why));
        }
        let (code, message) = self.told();
        refusal_of(code, message)
    }
}

fn unreadable(why: &str) -> String {
    format!("the stored workspace state cannot be read: {why}")
}

fn refusal_of(code: &str, message: String) -> Value {
    json!({ "errors": [{ "message": message, "extensions": { "code": code } }], "data": null })
}

/// The refusal of a write of the state the store did not make.
pub(crate) fn not_written(why: impl Display) -> Value {
    refusal_of("eck_store_error", format!("nothing was written: {why}"))
}

/// The refusal of a write of the state of which nobody can tell whether it was made.
pub(crate) fn perhaps_written(why: impl Display) -> Value {
    refusal_of(
        "eck_store_error",
        format!("whether the change was written is not known, do not repeat it: {why}"),
    )
}

impl StateServing {
    /// The answer `make` gives from one [`Current`], which was the current one at a moment while it ran.
    pub(crate) async fn settled<T, Making>(
        &self,
        make: impl Fn(Current) -> Making,
    ) -> Result<T, Unsettled>
    where
        Making: Future<Output = (T, Wrote)>,
    {
        for attempt in 1..=MAX_ATTEMPTS {
            let current = match self.current().await {
                Ok(current) => current,
                Err(error) => {
                    warn!(%error, "refused: the workspace state cannot be read");
                    return Err(Unsettled::Unreadable(error.to_string()));
                }
            };
            #[cfg(feature = "test-hooks")]
            self.at(super::ReadStage::Taken).await;
            let model = current.model();
            let (answer, wrote) = make(current).await;
            #[cfg(feature = "test-hooks")]
            self.at(super::ReadStage::Made).await;
            match (self.is_still(&model).await, wrote) {
                (Ok(true), _) | (_, Wrote::Unclear) => return Ok(answer),
                (Ok(false), Wrote::Nothing) => {
                    info!(attempt, "the model moved: the request is made again")
                }
                (Err(why), Wrote::Nothing) => return Err(Unsettled::Unreadable(why)),
                (Ok(false) | Err(_), Wrote::Records) => {
                    warn!("a write is done, and the model moved before its answer was read");
                    return Err(Unsettled::AnswerUnread);
                }
            }
        }
        Err(Unsettled::Moved)
    }

    async fn is_still(&self, model: &ModelStamp) -> Result<bool, String> {
        let mark = read_state_mark(self.store.as_ref())
            .await
            .map_err(|e| e.to_string())?;
        Ok(mark.is_some_and(|m| m.model() == *model))
    }
}
