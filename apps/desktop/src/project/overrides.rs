//! The AFF owns notes, timing groups, and native events. The companion file
//! stores only extension statements and references to native events.
use super::ProjectResult;
use arco_aff::{DecodedChart, SortMode, encode_statement};
use arco_chart::{
    Chart, Event, EventId, EventKind, PluginCurve, PluginKey, SceneAction, TimingGroupId,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Overrides {
    #[serde(rename = "ArcoOverride")]
    version: u32,
    events: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    group: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")]
    statement: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<PluginKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    curve: Option<PluginKey>,
}

#[derive(Serialize, Deserialize, Eq, Hash, PartialEq)]
#[serde(deny_unknown_fields)]
struct Target {
    time: i64,
    signature: String,
    occurrence: usize,
}

#[derive(Default)]
pub(super) struct Layer {
    pub original: Option<Vec<u8>>,
    pub stamp: Option<super::recovery::DiskStamp>,
    pub legacy: bool,
    pub missing_base: bool,
    native: HashMap<EventId, EventKind>,
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("Arco override · {reason}"),
    )
}

fn groups(chart: &Chart) -> impl Iterator<Item = (Option<TimingGroupId>, &[Event])> {
    std::iter::once((None, chart.events())).chain(
        chart
            .timing_groups()
            .iter()
            .map(|g| (Some(g.id), g.events())),
    )
}

fn signature(event: &Event) -> ProjectResult<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(encode_statement(event)?.as_bytes())
    ))
}

fn target(counts: &mut HashMap<String, usize>, event: &Event) -> ProjectResult<Target> {
    let sig = signature(event)?;
    let n = counts.entry(sig.clone()).or_default();
    let occurrence = *n;
    *n += 1;
    Ok(Target {
        time: event.kind.timing().0,
        signature: sig,
        occurrence,
    })
}

fn parse_statement(text: &str) -> ProjectResult<EventKind> {
    let result = arco_aff::decode(format!("ArcoFormat:1\n-\n{text}").as_bytes())?;
    let [event] = result.chart.events() else {
        return Err(invalid("Expected one statement").into());
    };
    if !result.chart.timing_groups().is_empty() || !event.kind.is_stage_extension() {
        return Err(invalid("Only extension statements are allowed").into());
    }
    Ok(event.kind.clone())
}

impl Layer {
    pub fn bind_legacy(&mut self, base: &Chart, combined: &Chart) {
        // Legacy full charts have no anchor IDs. Match unchanged native
        // statements first: a redline and a trackhide may share a timestamp.
        fn family(kind: &EventKind) -> u8 {
            match kind {
                EventKind::Camera(_) => 1,
                EventKind::SceneControl(c)
                    if matches!(
                        c.action,
                        SceneAction::TrackHide
                            | SceneAction::TrackShow
                            | SceneAction::TrackDisplay { .. }
                            | SceneAction::TrackTransition { .. }
                    ) =>
                {
                    2
                }
                EventKind::SceneControl(_) => 3,
                _ => 0,
            }
        }
        for ((_, a), (_, b)) in groups(base).zip(groups(combined)) {
            let key = |e: &Event| (e.kind.timing(), family(&e.kind));
            let mut candidates: HashMap<_, Vec<_>> = HashMap::new();
            for e in a.iter().filter(|e| family(&e.kind) != 0) {
                candidates.entry(key(e)).or_default().push(&e.kind);
            }
            for e in b
                .iter()
                .filter(|e| !e.kind.is_stage_extension() && family(&e.kind) != 0)
            {
                if let Some(events) = candidates.get_mut(&key(e))
                    && let Some(i) = events.iter().position(|original| **original == e.kind)
                {
                    events.remove(i);
                }
            }
            for e in b.iter().filter(|e| e.kind.is_stage_extension()) {
                if let Some(events) = candidates.get_mut(&key(e))
                    && !events.is_empty()
                {
                    self.native.insert(e.id, events.remove(0).clone());
                }
            }
        }
    }

    pub fn load(&mut self, base: &mut DecodedChart) -> ProjectResult<()> {
        self.native = base
            .chart
            .entries()
            .filter(|(_, e)| matches!(e.kind, EventKind::Camera(_) | EventKind::SceneControl(_)))
            .map(|(_, event)| (event.id, event.kind.clone()))
            .collect();
        let Some(bytes) = self.original.as_deref() else {
            return Ok(());
        };
        if self.legacy {
            return Ok(());
        }
        let overrides: Overrides = serde_json::from_slice(bytes)?;
        if overrides.version != 1 {
            return Err(invalid("Unsupported version").into());
        }
        let mut targets = HashMap::new();
        let mut group_ids = Vec::new();
        let used: HashSet<_> = overrides
            .events
            .iter()
            .filter_map(|e| e.target.as_ref().map(|t| (e.group, t.time)))
            .collect();
        for (index, (group, events)) in groups(&base.chart).enumerate() {
            group_ids.push(group);
            let mut counts = HashMap::new();
            for e in events {
                if used.contains(&(index, e.kind.timing().0))
                    && matches!(
                        e.kind,
                        EventKind::Arc(_) | EventKind::SceneControl(_) | EventKind::Camera(_)
                    )
                {
                    targets.insert((index, target(&mut counts, e)?), e.id);
                }
            }
        }
        for entry in overrides.events {
            let group = *group_ids
                .get(entry.group)
                .ok_or_else(|| invalid("Missing timing group"))?;
            let kind = entry
                .statement
                .as_deref()
                .map(parse_statement)
                .transpose()?;
            if let Some(key) = entry.target {
                let id = targets.remove(&(entry.group, key)).ok_or_else(|| {
                    invalid("Base event changed or missing; cannot safely apply override")
                })?;
                let mut event = base
                    .chart
                    .locate_note(id)
                    .ok_or_else(|| invalid("Missing event"))?
                    .event
                    .clone();
                match (&mut event.kind, kind) {
                    (EventKind::Arc(note), None)
                        if entry.color.is_some() || entry.curve.is_some() =>
                    {
                        note.spec.plugin_color = entry.color.map(Box::new);
                        note.spec.plugin_curve =
                            entry.curve.map(|key| Box::new(PluginCurve::new(key)));
                    }
                    (EventKind::Camera(_), Some(replacement @ EventKind::Camera(_)))
                    | (
                        EventKind::SceneControl(_),
                        Some(replacement @ EventKind::SceneControl(_)),
                    ) if entry.color.is_none() && entry.curve.is_none() => event.kind = replacement,
                    _ => return Err(invalid("Mismatched event type").into()),
                }
                base.chart
                    .replace_event(event)
                    .ok_or_else(|| invalid("Invalid replacement"))?;
            } else if let Some(kind) = kind
                && entry.color.is_none()
                && entry.curve.is_none()
            {
                base.chart
                    .push_event_in(group, kind)
                    .ok_or_else(|| invalid("Missing group"))?;
            } else {
                return Err(invalid("Missing target or statement").into());
            }
        }
        Ok(())
    }

    pub fn remember_native(&mut self, chart: &Chart) {
        for (_, e) in chart.entries() {
            if matches!(e.kind, EventKind::SceneControl(_) | EventKind::Camera(_))
                && !e.kind.is_stage_extension()
            {
                self.native.insert(e.id, e.kind.clone());
            }
        }
    }

    pub fn split(
        &self,
        chart: &Chart,
        mode: SortMode,
    ) -> ProjectResult<(Vec<u8>, Option<Vec<u8>>)> {
        let mut base = Chart::default();
        base.audio_offset = chart.audio_offset;
        base.timing_point_density_factor = chart.timing_point_density_factor;
        base.additional_metadata = chart
            .additional_metadata
            .iter()
            .filter(|(k, _)| k != "ArcoFormat")
            .cloned()
            .collect();
        let mut entries = Vec::new();
        for (group, (id, events)) in groups(chart).enumerate() {
            let out = id.map(|_| {
                base.push_timing_group(chart.timing_groups()[group - 1].attributes.clone())
            });
            let mut counts = HashMap::new();
            let times: HashSet<_> = events
                .iter()
                .filter_map(|e| match &e.kind {
                    EventKind::Arc(arc)
                        if arc.spec.plugin_color.is_some() || arc.spec.plugin_curve.is_some() =>
                    {
                        Some(e.kind.timing())
                    }
                    k if k.is_stage_extension() => self.native.get(&e.id).map(EventKind::timing),
                    _ => None,
                })
                .collect();
            for event in events {
                let mut native = event.clone();
                let mut row = Entry {
                    group,
                    target: None,
                    statement: None,
                    color: None,
                    curve: None,
                };
                if let EventKind::Arc(arc) = &mut native.kind {
                    row.color = arc.spec.plugin_color.take().map(|c| *c);
                    row.curve = arc.spec.plugin_curve.take().map(|c| c.key);
                } else if native.kind.is_stage_extension() {
                    row.statement = Some(encode_statement(event)?);
                    let Some(previous) = self.native.get(&event.id).filter(|k| {
                        std::mem::discriminant(*k) == std::mem::discriminant(&event.kind)
                    }) else {
                        entries.push(row);
                        continue;
                    };
                    native.kind = previous.clone();
                }
                if times.contains(&native.kind.timing())
                    && matches!(
                        native.kind,
                        EventKind::Arc(_) | EventKind::SceneControl(_) | EventKind::Camera(_)
                    )
                {
                    let key = target(&mut counts, &native)?;
                    if row.color.is_some() || row.curve.is_some() || row.statement.is_some() {
                        row.target = Some(key);
                        entries.push(row);
                    }
                }
                base.push_event_in(out, native.kind)
                    .ok_or_else(|| invalid("Missing group"))?;
            }
        }
        let overlay = if entries.is_empty() && self.original.is_none() {
            None
        } else {
            Some(serde_json::to_vec_pretty(&Overrides {
                version: 1,
                events: entries,
            })?)
        };
        Ok((arco_aff::encode(&base, mode)?, overlay))
    }
}
