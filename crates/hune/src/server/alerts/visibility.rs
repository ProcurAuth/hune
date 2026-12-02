// SPDX-License-Identifier: MIT OR Apache-2.0
//! The display filter of 27.14 for the items of an alert: the incidents, the silences of an alert and the sends of a
//! channel. An item shows when its alert shows: steps 1 to 5 of 27.14 with `alert.read` only in step 3. An item of an
//! alert that the catalog does not hold shows when `alert.read` on the service (match `node`) is `true`.

use super::common;
use super::gate::{self, FolderAccess, FolderInput, Step3};
use super::limits::MAX_ROWS_EXAMINED;
use crate::server::ctx::Ctx;
use crate::server::error::ApiError;
use crate::server::state::Services;
use hune_core::ids::Uid;
use std::collections::HashMap;

/// The most questions of step 5 of 27.14 on one page of items.
pub const PAGE_QUESTIONS: usize = 200;

/// The visibility of the alerts of one page of items, asked as the items come, with at most `PAGE_QUESTIONS`
/// questions of step 5.
pub struct Oracle<'a> {
    ctx: &'a Ctx,
    services: &'a Services,
    folders: HashMap<String, Option<FolderAccess>>,
    alerts: HashMap<String, bool>,
    service: Option<bool>,
    used: usize,
}

/// The answer of the oracle for one alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// The alert shows.
    Yes,
    /// The alert is hidden.
    No,
    /// The page reached its bound of questions: the page ends here with a `next` value (27.14).
    Stop,
}

impl<'a> Oracle<'a> {
    /// Asks steps 1 to 3 for the folders of the alerts `uids` now.
    pub async fn new(ctx: &'a Ctx, services: &'a Services, uids: &[&str]) -> Result<Oracle<'a>, ApiError> {
        let mut ids: Vec<String> = uids
            .iter()
            .filter_map(|u| Uid::parse(u).ok())
            .filter_map(|u| common::entry(services, &u))
            .map(|e| e.folder().as_str().to_owned())
            .collect();
        ids.sort();
        ids.dedup();
        let inputs: Vec<FolderInput> = ids.iter().map(|id| FolderInput { id: id.clone(), read_only: false }).collect();
        let access = gate::folders(ctx, &inputs, Step3::ReadOnly).await?;
        Ok(Oracle {
            ctx,
            services,
            folders: ids.into_iter().zip(access).collect(),
            alerts: HashMap::new(),
            service: None,
            used: 0,
        })
    }

    /// Tells if the alert `uid` shows. `upcoming` gives the next uids of the page, so that one display call can ask
    /// for a window of them.
    pub async fn seen(&mut self, uid: &str, upcoming: &[&str]) -> Result<Seen, ApiError> {
        let entry = Uid::parse(uid).ok().and_then(|u| common::entry(self.services, &u));
        let Some(entry) = entry else {
            // An alert that the catalog does not hold: `alert.read` on the service, one question for the page.
            if self.service.is_none() {
                self.service = Some(gate::service_read(self.ctx).await?);
            }
            return Ok(if self.service == Some(true) { Seen::Yes } else { Seen::No });
        };
        let folder = entry.folder().as_str().to_owned();
        match self.folders.get(&folder).copied().flatten() {
            None => return Ok(Seen::No),
            Some(access) if access.covers => return Ok(Seen::Yes),
            Some(_) => {}
        }
        if let Some(seen) = self.alerts.get(uid) {
            return Ok(if *seen { Seen::Yes } else { Seen::No });
        }
        if self.used >= PAGE_QUESTIONS {
            return Ok(Seen::Stop);
        }
        // Step 5: `alert.read` on A(u) for this alert and the next alerts of the same folder that need it.
        let mut window: Vec<(String, String)> = vec![(folder.clone(), uid.to_owned())];
        for next in upcoming {
            if window.len() + self.used >= PAGE_QUESTIONS {
                break;
            }
            if self.alerts.contains_key(*next) || window.iter().any(|(_, u)| u == next) {
                continue;
            }
            let same = Uid::parse(next)
                .ok()
                .and_then(|u| common::entry(self.services, &u))
                .is_some_and(|e| e.folder().as_str() == folder);
            if same {
                window.push((folder.clone(), (*next).to_owned()));
            }
        }
        let answers = gate::alerts(self.ctx, &window).await?;
        self.used += window.len();
        for ((_, u), seen) in window.into_iter().zip(answers) {
            self.alerts.insert(u, seen);
        }
        Ok(if self.alerts.get(uid).copied().unwrap_or(false) { Seen::Yes } else { Seen::No })
    }
}

/// The alerts of a list of uids that the subject can read, by the procedure of 27.14, for an answer that is not a
/// page: the sends of a channel (27.12). An alert past the bound of the questions counts as hidden.
pub async fn readable_uids<'u>(
    ctx: &Ctx,
    services: &Services,
    uids: impl Iterator<Item = &'u str>,
) -> Result<HashMap<String, bool>, ApiError> {
    let mut list: Vec<&str> = uids.collect();
    list.sort_unstable();
    list.dedup();
    list.truncate(MAX_ROWS_EXAMINED);
    let mut oracle = Oracle::new(ctx, services, &list).await?;
    let mut out = HashMap::with_capacity(list.len());
    for (i, uid) in list.iter().enumerate() {
        let seen = oracle.seen(uid, &list[i + 1..]).await?;
        out.insert((*uid).to_owned(), seen == Seen::Yes);
    }
    Ok(out)
}
