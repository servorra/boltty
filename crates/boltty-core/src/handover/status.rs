//! Saving the server status (start time, activity per minute) for a server update; see `crate::handover`.
//!
//! Connections are not carried: every connection ends at the update and its client connects again.

use super::{ACTIVITY_MINUTES, Activity, Status};
use crate::handover::{Reader, Result, Writer, error, restore_ago, save_ago};
use std::{collections::BTreeMap, sync::Mutex};

impl Status {
    pub(crate) fn save(&self, w: &mut Writer) {
        let Status { started, connections: _, activity } = self;
        save_ago(w, *started);
        let activity = activity.lock().unwrap();
        let Activity { buckets, minute, current } = &*activity;
        for bucket in buckets {
            w.u64(*bucket);
        }
        w.u64(*minute);
        w.usize(*current);
    }

    pub(crate) fn restore(r: &mut Reader<'_>) -> Result<Status> {
        let started = restore_ago(r)?;
        let mut buckets = [0u64; ACTIVITY_MINUTES];
        for bucket in &mut buckets {
            *bucket = r.u64()?;
        }
        let minute = r.u64()?;
        let current = r.usize()?;
        if current >= ACTIVITY_MINUTES {
            return Err(error("the activity ring's position is outside it"));
        }
        Ok(Status {
            started,
            connections: Mutex::new(BTreeMap::new()),
            activity: Mutex::new(Activity { buckets, minute, current }),
        })
    }
}
