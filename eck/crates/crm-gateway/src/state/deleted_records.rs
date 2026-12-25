//! The navigation menu items of a deleted record go with it (WP-075): the reference does it in a job some seconds after the delete,
//! here it follows the delete at once, as a write of the state with its own events. A record that comes back does not bring them back.

use std::collections::BTreeSet;
use std::sync::Arc;

use crm_store::StateWriteError;
use crm_views::Context;
use tracing::{info, warn};

use super::write::{Made, MAX_ATTEMPTS};
use super::{Current, StateServing};

impl Current {
    /// The records of the objects `concerned` that an item would go with.
    pub(crate) fn records_in_the_menu(
        &self,
        concerned: impl Fn(&str) -> bool,
    ) -> BTreeSet<(String, String)> {
        let mut found = BTreeSet::new();
        if self.stale.is_some() {
            return found;
        }
        for item in self
            .state
            .navigation_items()
            .filter(|i| i.view_id.is_none())
        {
            if let Some((object, record)) = crm_state::navigation::target(item) {
                if concerned(object) {
                    found.insert((object.to_owned(), record.to_owned()));
                }
            }
        }
        found
    }
}

impl StateServing {
    /// Removes the items of deleted records, after the answer to the delete.
    pub fn records_deleted(self: &Arc<Self>, workspace: String, records: BTreeSet<String>) {
        if records.is_empty() {
            return;
        }
        let this = self.clone();
        tokio::spawn(async move {
            if let Err(why) = this.remove_items_of(workspace, &records).await {
                warn!(%why, "the navigation menu items of deleted records stay");
            }
        });
    }

    async fn remove_items_of(
        self: &Arc<Self>,
        workspace: String,
        records: &BTreeSet<String>,
    ) -> Result<(), String> {
        for _ in 0..MAX_ATTEMPTS {
            let held = self.writing.clone().lock_owned().await;
            let current = self.current().await.map_err(|e| e.to_string())?;
            if current.stale.is_some() {
                return Err("the stored workspace state is stale".into());
            }
            let context = Context {
                workspace_id: workspace.clone(),
                application_id: current
                    .state
                    .views
                    .custom_application_id
                    .clone()
                    .ok_or("the workspace's own application is not known")?,
            };
            let (next, effects) = current
                .state
                .without_items_of(&context, records, &mut Made)
                .map_err(|e| e.to_string())?;
            if effects.removes.is_empty() {
                return Ok(());
            }
            let items = effects.removes.len();
            match self
                .commit(held, &current, next, effects, workspace.clone())
                .await?
            {
                Ok(_) => {
                    info!(
                        items,
                        "the navigation menu items of deleted records are gone"
                    );
                    return Ok(());
                }
                Err(StateWriteError::Moved(_)) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("the stored state moved each time".into())
    }
}
