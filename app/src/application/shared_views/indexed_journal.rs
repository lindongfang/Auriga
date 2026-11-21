//! Worker-owned reduction; readers use immutable roots and bounded metadata lock scopes.
use super::{RetainedRaw, journal::ContentIdentity};
use crate::domain::{
    shared_projection::{
        FieldEvidence, FieldKnowledge, ProjectedField, ProjectedItemVersion, RawFieldReference,
        StructuredItemKind, TOOL_FIELD_COUNT,
    },
    shared_view::{AnchorId, ProjectionState, RawRecordId, ViewEpoch, ViewError},
    shared_view_log::{AppendLog, LogSnapshot},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, RwLock},
};

#[derive(Clone, Copy)]
pub enum FieldChange {
    Keep,
    Set {
        knowledge: FieldKnowledge,
        span: Option<(usize, usize)>,
        code: Option<u8>,
        append: bool,
    },
}
#[derive(Clone)]
pub struct ProjectionEnvelope {
    pub session: Option<Arc<str>>,
    pub identity: Option<ContentIdentity>,
    pub kind: StructuredItemKind,
    pub fields: [FieldChange; TOOL_FIELD_COUNT],
    pub projection: ProjectionState,
    pub failure: Option<ViewError>,
    pub candidate_subagent_refs: Vec<Arc<str>>,
    pub(crate) observation: super::read_observation::ReadObservation,
}
impl ProjectionEnvelope {
    pub(crate) const fn unknown(session: Option<Arc<str>>) -> Self {
        Self {
            session,
            identity: None,
            kind: StructuredItemKind::UnknownStructured,
            fields: [FieldChange::Keep; TOOL_FIELD_COUNT],
            projection: ProjectionState::PartialKnownStructure,
            failure: None,
            candidate_subagent_refs: Vec::new(),
            observation: super::read_observation::ReadObservation::unavailable(),
        }
    }
}
pub trait ViewProjector<R>: Send + Sync + 'static {
    fn inspect(&self, raw: &R) -> ProjectionEnvelope;
}
pub struct RawRecord<R> {
    pub segment: ViewEpoch,
    pub segment_index: usize,
    pub raw: R,
    pub id: RawRecordId,
    pub revision: u64,
    pub sequence: u64,
    pub receipt_order: u64,
}
pub struct AnchorPublication {
    pub segment: ViewEpoch,
    pub segment_index: usize,
    pub first_revision: u64,
    #[cfg(all(windows, any(test, feature = "shared-view-acceptance-fixtures")))]
    pub namespace: Option<u8>,
    pub versions: RwLock<LogSnapshot<ProjectedItemVersion>>,
}
pub struct ProjectionVersion {
    pub anchor: AnchorId,
    pub first_position: u64,
    pub version: Arc<ProjectedItemVersion>,
}
struct AnchorWorker {
    publication: Arc<AnchorPublication>,
    versions: AppendLog<ProjectedItemVersion>,
    fields: [ProjectedField; TOOL_FIELD_COUNT],
    content: AppendLog<RawFieldReference>,
    content_start: usize,
    latest_raw: RawRecordId,
    latest_kind: StructuredItemKind,
}
pub struct IndexedJournal<R> {
    epoch: ViewEpoch,
    revision: u64,
    records: AppendLog<RawRecord<R>>,
    anchors: AppendLog<AnchorPublication>,
    workers: Vec<AnchorWorker>,
    identities: HashMap<(crate::domain::EntityId, ContentIdentity), AnchorId>,
    known_subagents: HashSet<Arc<str>>,
    pending_delegations: HashMap<(crate::domain::EntityId, usize), Vec<Arc<str>>>,
    projection: ProjectionState,
    versions: AppendLog<ProjectionVersion>,
}
pub struct JournalSnapshot<R> {
    pub epoch: ViewEpoch,
    pub revision: u64,
    pub records: LogSnapshot<RawRecord<R>>,
    pub anchors: LogSnapshot<AnchorPublication>,
    pub projection: ProjectionState,
    pub versions: LogSnapshot<ProjectionVersion>,
}
impl<R> Clone for JournalSnapshot<R> {
    fn clone(&self) -> Self {
        Self {
            epoch: self.epoch,
            revision: self.revision,
            records: self.records.clone(),
            anchors: self.anchors.clone(),
            projection: self.projection,
            versions: self.versions.clone(),
        }
    }
}
impl<R: RetainedRaw> IndexedJournal<R> {
    pub(crate) fn new() -> Result<Self, ViewError> {
        Ok(Self {
            epoch: ViewEpoch::fresh()?,
            revision: 0,
            records: AppendLog::new()?,
            anchors: AppendLog::new()?,
            workers: Vec::new(),
            identities: HashMap::new(),
            known_subagents: HashSet::new(),
            pending_delegations: HashMap::new(),
            projection: ProjectionState::Available,
            versions: AppendLog::new()?,
        })
    }
    pub(crate) fn snapshot(&self) -> Result<JournalSnapshot<R>, ViewError> {
        Ok(JournalSnapshot {
            epoch: self.epoch,
            revision: self.revision,
            records: self.records.snapshot()?,
            anchors: self.anchors.snapshot()?,
            projection: self.projection,
            versions: self.versions.snapshot()?,
        })
    }
    #[allow(
        clippy::too_many_arguments,
        reason = "One immutable raw record carries original receipt, platform revision and independent segment address"
    )]
    pub(crate) fn append_segment_at(
        &mut self,
        segment: ViewEpoch,
        segment_index: usize,
        id: RawRecordId,
        revision: u64,
        raw: R,
        sequence: u64,
        receipt_order: u64,
        envelope: ProjectionEnvelope,
    ) -> Result<RawRecordId, ViewError> {
        if revision <= self.revision {
            return Err(ViewError::InvalidCursor);
        }
        let length = raw.len();
        let record_index = self.records.append(RawRecord {
            segment,
            segment_index,
            raw,
            id,
            revision,
            sequence,
            receipt_order,
        })?;
        self.revision = revision;
        if envelope.projection == ProjectionState::PartialKnownStructure
            && self.projection == ProjectionState::Available
        {
            self.projection = ProjectionState::PartialKnownStructure;
        }
        if let Some(error) = envelope.failure {
            self.projection = ProjectionState::ProjectionUnavailable;
            return Err(error);
        }
        let projected = self.project(
            segment,
            segment_index,
            id,
            revision,
            (record_index, length),
            envelope,
        );
        if projected.is_err() {
            self.projection = ProjectionState::ProjectionUnavailable;
        }
        projected.map(|()| id)
    }
    #[allow(
        clippy::too_many_lines,
        reason = "The fixed schema reduction publishes the anchor version only after all exact raw references have been validated"
    )]
    fn project(
        &mut self,
        segment: ViewEpoch,
        segment_index: usize,
        raw: RawRecordId,
        revision: u64,
        (record_index, length): (usize, usize),
        envelope: ProjectionEnvelope,
    ) -> Result<(), ViewError> {
        let anchor = if let Some(anchor) = envelope
            .identity
            .as_ref()
            .and_then(|id| self.identities.get(&(segment.as_entity_id(), id.clone())))
            .copied()
        {
            anchor
        } else {
            self.workers
                .try_reserve(1)
                .map_err(|_| ViewError::AllocationFailure)?;
            if envelope.identity.is_some() {
                self.identities
                    .try_reserve(1)
                    .map_err(|_| ViewError::AllocationFailure)?;
            }
            let versions = AppendLog::new()?;
            let content = AppendLog::new()?;
            #[cfg(all(windows, any(test, feature = "shared-view-acceptance-fixtures")))]
            let namespace = envelope.identity.as_ref().map(|id| match id {
                ContentIdentity::Message(_) => 1,
                ContentIdentity::Tool(_) => 2,
                ContentIdentity::Subagent(_) => 3,
                ContentIdentity::Delegation(_) => 4,
            });
            let position = self.anchors.append(AnchorPublication {
                segment,
                segment_index,
                first_revision: revision,
                #[cfg(all(windows, any(test, feature = "shared-view-acceptance-fixtures")))]
                namespace,
                versions: RwLock::new(versions.snapshot()?),
            })?;
            let publication = self.anchors.snapshot()?.get(position)?;
            let anchor = AnchorId(position);
            self.workers.push(AnchorWorker {
                publication,
                versions,
                fields: std::array::from_fn(|_| ProjectedField::unknown()),
                content,
                content_start: 0,
                latest_raw: raw,
                latest_kind: envelope.kind,
            });
            if let Some(id) = &envelope.identity {
                self.identities
                    .insert((segment.as_entity_id(), id.clone()), anchor);
            }
            anchor
        };
        let mut effective_kind = envelope.kind;
        let subagent_identity = if envelope.kind == StructuredItemKind::Subagent {
            if let Some(ContentIdentity::Subagent(child_id)) = envelope.identity {
                self.known_subagents.insert(Arc::clone(&child_id));
                Some(child_id)
            } else {
                None
            }
        } else {
            if matches!(
                envelope.kind,
                StructuredItemKind::Tool | StructuredItemKind::Delegation
            ) && !envelope.candidate_subagent_refs.is_empty()
            {
                if matches_known_subagent(&self.known_subagents, &envelope.candidate_subagent_refs)
                {
                    effective_kind = StructuredItemKind::Delegation;
                } else {
                    effective_kind = StructuredItemKind::Tool;
                    self.pending_delegations.insert(
                        (segment.as_entity_id(), anchor.0),
                        envelope.candidate_subagent_refs,
                    );
                }
            } else if let Some(worker) = self.workers.get(anchor.0)
                && worker.latest_kind == StructuredItemKind::Delegation
                && matches!(
                    envelope.kind,
                    StructuredItemKind::Tool | StructuredItemKind::Delegation
                )
            {
                effective_kind = StructuredItemKind::Delegation;
            }
            None
        };
        let worker = self
            .workers
            .get_mut(anchor.0)
            .ok_or(ViewError::ProjectionFailure)?;
        worker.latest_raw = raw;
        worker.latest_kind = effective_kind;
        for (index, change) in envelope.fields.into_iter().enumerate() {
            let FieldChange::Set {
                knowledge,
                span,
                code,
                append,
            } = change
            else {
                continue;
            };
            let reference = if let Some((start, end)) = span {
                if start > end || end > length {
                    return Err(ViewError::ProjectionFailure);
                }
                Some(RawFieldReference {
                    record: raw,
                    record_index,
                    start,
                    end,
                    append,
                })
            } else {
                None
            };
            let evidence = if index == 0 {
                if !append {
                    worker.content_start = worker.content.snapshot()?.len();
                }
                if let Some(reference) = reference {
                    worker.content.append(reference)?;
                }
                let log = worker.content.snapshot()?;
                let end = log.len();
                Some(FieldEvidence {
                    log,
                    start: worker.content_start,
                    end,
                })
            } else {
                None
            };
            worker.fields[index] = ProjectedField {
                knowledge,
                raw: reference,
                code,
                evidence,
            };
        }
        let version_position = worker.versions.append(ProjectedItemVersion {
            segment,
            revision,
            raw,
            kind: effective_kind,
            fields: worker.fields.clone(),
        })?;
        let published = worker.versions.snapshot()?;
        self.versions.append(ProjectionVersion {
            anchor,
            first_position: worker.publication.first_revision,
            version: published.get(version_position)?,
        })?;
        *worker
            .publication
            .versions
            .write()
            .map_err(|_| ViewError::ReadFailure)? = published;
        if let Some(child_id) = subagent_identity {
            self.upgrade_pending_delegations(segment, revision, &child_id)?;
        }
        Ok(())
    }

    fn upgrade_pending_delegations(
        &mut self,
        segment: ViewEpoch,
        revision: u64,
        child_id: &str,
    ) -> Result<(), ViewError> {
        let seg_id = segment.as_entity_id();
        let ready: Vec<(crate::domain::EntityId, usize)> = self
            .pending_delegations
            .iter()
            .filter(|((s, _), refs)| *s == seg_id && matches_subagent_refs(child_id, refs))
            .map(|(k, _)| *k)
            .collect();
        for key in ready {
            self.pending_delegations.remove(&key);
            let anchor = AnchorId(key.1);
            let Some(worker) = self.workers.get_mut(anchor.0) else {
                continue;
            };
            if worker.latest_kind == StructuredItemKind::Delegation {
                continue;
            }
            worker.latest_kind = StructuredItemKind::Delegation;
            let version_position = worker.versions.append(ProjectedItemVersion {
                segment,
                revision,
                raw: worker.latest_raw,
                kind: StructuredItemKind::Delegation,
                fields: worker.fields.clone(),
            })?;
            let published = worker.versions.snapshot()?;
            self.versions.append(ProjectionVersion {
                anchor,
                first_position: worker.publication.first_revision,
                version: published.get(version_position)?,
            })?;
            *worker
                .publication
                .versions
                .write()
                .map_err(|_| ViewError::ReadFailure)? = published;
        }
        Ok(())
    }
}

fn percent_decode_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

const fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn matches_subagent_refs(known_child: &str, refs: &[Arc<str>]) -> bool {
    let tail_decoded = known_child
        .rsplit_once(":subagent:")
        .map(|(_, tail)| (tail, percent_decode_component(tail)));
    refs.iter().any(|candidate| {
        let c = candidate.as_ref();
        c == known_child
            || tail_decoded
                .as_ref()
                .is_some_and(|(raw_tail, decoded)| c == *raw_tail || c == decoded.as_str())
    })
}

fn matches_known_subagent(known: &HashSet<Arc<str>>, refs: &[Arc<str>]) -> bool {
    known
        .iter()
        .any(|known_child| matches_subagent_refs(known_child.as_ref(), refs))
}
impl<R: RetainedRaw> JournalSnapshot<R> {
    pub(crate) fn item(&self, index: usize) -> Result<Arc<ProjectedItemVersion>, ViewError> {
        let anchor = self.anchors.get(index)?;
        let versions = anchor
            .versions
            .read()
            .map_err(|_| ViewError::ReadFailure)?
            .clone();
        let mut low = 0;
        let mut high = versions.len();
        while low < high {
            let middle = low + (high - low) / 2;
            if versions.get(middle)?.revision <= self.revision {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let position = low.checked_sub(1).ok_or(ViewError::InvalidCursor)?;
        versions.get(position)
    }
}
