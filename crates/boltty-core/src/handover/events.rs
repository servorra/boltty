//! Saving the server's event rings (agent events, recent activity, audit records, program notifications) and its
//! switches for a server update; see `crate::handover`.
//!
//! Event numbers go on where they stopped, so an agent that read up to event N asks for "after N" and misses
//! nothing. Waits and their signals are not carried: every waiting connection ends at the update.

use super::{AuditRing, Audits, Event, EventRing, RecentEvent, RecentRing, Safety};
use crate::handover::{Reader, Result, Writer, error, restore_ago, restore_json, save_ago, save_json};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

/// Entries any one ring may hold after a restore: far above what the rings keep, low enough to bound a damaged
/// count.
const MAX_ITEMS: usize = 1 << 20;

impl Safety {
    /// Writes the switches (agent access epoch and latch, the AI features switch) and every ring.
    pub(crate) fn save(&self, w: &mut Writer) {
        w.u64(self.epoch.load(Ordering::Acquire));
        w.bool(self.latched.load(Ordering::Acquire));
        w.bool(self.post_ai.load(Ordering::Acquire));
        w.bool(self.post_ai_forced.load(Ordering::Acquire));
        w.u64(self.post_ai_epoch.load(Ordering::Acquire));
        self.policy.save_extra(w);
        self.status.save(w);
        {
            let events = self.events.lock().unwrap();
            // The dropped marks are not carried: the new server starts with none (see `forgotten` below).
            let EventRing { next, items, .. } = &*events;
            w.u64(*next);
            w.seq(items.iter(), |w, event| {
                let Event { seq, recorded, tab_id, allowed: _, value, encoded_len } = event;
                w.u64(*seq);
                save_ago(w, *recorded);
                w.str(tab_id);
                save_json(w, value);
                w.usize(*encoded_len);
            });
        }
        {
            let recent = self.recent.lock().unwrap();
            let RecentRing { next, items } = &*recent;
            w.u64(*next);
            w.seq(items.iter(), |w, RecentEvent { recorded, value }| {
                save_ago(w, *recorded);
                save_json(w, value);
            });
        }
        {
            let audit = self.audit.lock().unwrap();
            let Audits { next, tabs } = &*audit;
            w.u64(*next);
            w.seq(tabs.iter(), |w, (tab_id, ring)| {
                let AuditRing { records, evicted, last } = ring;
                w.str(tab_id);
                w.seq(records.iter(), save_json);
                w.u64(*evicted);
                w.u64(*last);
            });
        }
        {
            let notices = self.notices.lock().unwrap();
            let (next, items) = &*notices;
            w.u64(*next);
            w.seq(items.iter(), save_json);
        }
        self.ai.lock().unwrap().save(w);
        self.agent_events.save(w);
    }

    /// Reads what [`Safety::save`] wrote into a new `Safety`. `allowed` gives each saved event its tab's access
    /// switch; an event of a tab that is gone gets one that is off, as a closed tab's events are to agents.
    pub(crate) fn restore(r: &mut Reader<'_>, allowed: &dyn Fn(&str) -> Option<Arc<AtomicBool>>) -> Result<Safety> {
        let mut safety = Safety::new();
        // The planted fault `kept-limits-default-on-update` limits the output before the settings are read.
        if !crate::faults::planted("kept-limits-default-on-update") {
            safety.kept = super::kept_output::Limits::before_settings();
        }
        safety.restore_into(r, allowed)?;
        Ok(safety)
    }

    fn restore_into(&mut self, r: &mut Reader<'_>, allowed: &dyn Fn(&str) -> Option<Arc<AtomicBool>>) -> Result<()> {
        self.epoch.store(r.u64()?, Ordering::Release);
        self.latched.store(r.bool()?, Ordering::Release);
        self.post_ai.store(r.bool()?, Ordering::Release);
        self.post_ai_forced.store(r.bool()?, Ordering::Release);
        self.post_ai_epoch.store(r.u64()?, Ordering::Release);
        self.policy.restore_extra(r)?;
        self.status = super::status::Status::restore(r)?;
        let next = r.u64()?;
        let items = r.seq(32, |r| {
            let seq = r.u64()?;
            let recorded = restore_ago(r)?;
            let tab_id = r.string()?;
            let value = restore_json(r)?;
            let encoded_len = r.usize()?;
            let allowed = allowed(&tab_id).unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
            Ok(Event { seq, recorded, tab_id, allowed, value, encoded_len })
        })?;
        if items.len() > MAX_ITEMS {
            return Err(error("too many events"));
        }
        // The old server's dropped marks are not carried, so every event before `next` counts as dropped unmarked:
        // a wait that has not read up to it gets the plain gap, as before the marks.
        *self.events.lock().unwrap() =
            EventRing { next, items: items.into(), dropped: std::collections::BTreeMap::new(), forgotten: next };
        let next = r.u64()?;
        let items = r.seq(16, |r| Ok(RecentEvent { recorded: restore_ago(r)?, value: restore_json(r)? }))?;
        if items.len() > MAX_ITEMS {
            return Err(error("too many recent events"));
        }
        *self.recent.lock().unwrap() = RecentRing { next, items: items.into() };
        let next = r.u64()?;
        let tabs = r.seq(24, |r| {
            let tab_id = r.string()?;
            let records = r.seq(8, restore_json)?;
            if records.len() > MAX_ITEMS {
                return Err(error("too many audit records"));
            }
            Ok((tab_id, AuditRing { records: records.into(), evicted: r.u64()?, last: r.u64()? }))
        })?;
        *self.audit.lock().unwrap() = Audits { next, tabs: tabs.into_iter().collect() };
        let next = r.u64()?;
        let items = r.seq(8, restore_json)?;
        if items.len() > MAX_ITEMS {
            return Err(error("too many notices"));
        }
        *self.notices.lock().unwrap() = (next, items.into());
        *self.ai.lock().unwrap() = super::ai_help::Settings::restore(r)?;
        self.agent_events.restore_into(r)?;
        Ok(())
    }
}
