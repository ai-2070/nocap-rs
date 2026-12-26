//! Laws about [`CapPartReceiver`], for `cargo nocap test`.
//!
//! A child of `receiver`, because the invariant is about its private fields.
//! `scripts/net-laws.sh` puts it into a checkout of Net.
//!
//! The receiver takes parts its caller has verified, so the origins here are
//! honest about one thing: a version `(era, revision)` of an entry has one
//! body. Everything else is arbitrary: order, loss, repeats, part numbers and
//! counts that contradict each other, clocks that step back.

use std::collections::{BTreeMap, BTreeSet};

use nocap::{law, Source, Value};

use super::*;
use crate::cap_part::{
    encode_records_part, encode_refresh_part, encode_slice_part, PartHeader, UnsignedPart,
    MAX_SLICE_DATA, PART_SIGNATURE_SIZE,
};

/// Small enough that a short trace reaches every budget.
const PROFILE: ReceiverProfile = ReceiverProfile {
    max_partials_per_peer: 2,
    max_entry_bytes: 4_000,
    multipart_window_ms: 5_000,
    max_revisions: 4,
    future_skew_ms: 30_000,
    max_entries_per_stream: 3,
    max_stream_bytes: 4_500,
    max_streams: 2,
    max_parts_per_stream: 12,
    max_ttl_secs: 100,
};

const START: Now = Now {
    mono_ms: 0,
    unix_ms: 1_000_000,
};

// ─────────────────────────────── the inputs ───────────────────────────────

/// Entries 0 to 3 fit a part. 4 and 5 take two and three slices, 6 is over
/// `max_entry_bytes`.
type EntryNo = u8;

fn kind(entry: EntryNo) -> EntryKind {
    EntryKind(entry % 3)
}

fn id(entry: EntryNo) -> String {
    format!("e{entry}")
}

/// The one body that `entry` has at this version.
fn body(entry: EntryNo, (era, revision): (u64, u32)) -> Vec<u8> {
    let len = match entry {
        4 => 1_500,
        5 => 2_600,
        6 => 5_000,
        small => 10 + usize::from(small),
    };
    let mut body = format!("{entry}/{era}/{revision}/").into_bytes();
    let salt = era.wrapping_mul(31).wrapping_add(u64::from(revision)) as u8;
    body.extend((0..len).map(|i| (i as u8).wrapping_mul(7) ^ salt));
    body
}

fn record_bytes(entry: EntryNo, version: (u64, u32)) -> Vec<u8> {
    EntryRecord::upsert(kind(entry), &id(entry), &body(entry, version))
        .to_bytes()
        .expect("a valid record")
}

#[derive(Clone, Debug)]
enum Content {
    /// Entries, each upserted (`true`) or removed.
    Records(Vec<(EntryNo, bool)>),
    Slice(EntryNo, u16),
    Refresh,
}

/// One part, and who delivers it.
#[derive(Clone, Debug)]
struct Message {
    peer: u64,
    origin: u64,
    era: u64,
    revision: u32,
    part_number: u16,
    part_count: u16,
    expiry: u32,
    content: Content,
}

impl Value for Message {
    fn draw(source: &mut Source) -> Self {
        let content = match source.up_to(5) {
            0..=2 => {
                let mut records = vec![(source.up_to(3) as EntryNo, source.up_to(3) != 0)];
                records.extend(source.list(3, |s| (s.up_to(3) as EntryNo, s.up_to(3) != 0)));
                Content::Records(records)
            }
            3 | 4 => {
                let entry = source.pick(&[4, 5, 6]);
                Content::Slice(entry, source.up_to(2) as u16)
            }
            _ => Content::Refresh,
        };
        // Mostly one era and one count per revision, as an origin would send:
        // if every part contradicted the last, few would be taken in.
        let era = match source.up_to(15) {
            0..=11 => 1_000_000,
            12 | 13 => 1_000_001,
            14 => 999_000,
            _ => 1_900_000,
        };
        let revision = source.pick(&[0, 0, 1, 1, 2, 2, 3, 4]);
        let part_count = match source.up_to(7) {
            7 => source.pick(&[1, 2, 9]),
            _ => [4, 3, 3, 2, 1][revision as usize],
        };
        let part_number = match content {
            Content::Refresh => 0,
            _ => source.up_to(u64::from(part_count) - 1) as u16,
        };
        Self {
            peer: source.up_to(1),
            origin: source.up_to(2),
            era,
            revision,
            part_number,
            part_count,
            // Next to the seconds that waiting leads to.
            expiry: source.pick(&[1_150, 1_000, 1_001, 1_002, 1_040, 1_041, 1_120]),
            content,
        }
    }
}

impl Message {
    fn stream(&self) -> StreamId {
        StreamId {
            origin: self.origin,
            scope: 0,
        }
    }

    fn header(&self) -> PartHeader {
        PartHeader {
            hop_count: 0,
            entity_id: [self.origin as u8; 32],
            scope: 0,
            era: self.era,
            revision: self.revision,
            part_number: self.part_number,
            part_count: self.part_count,
            expiry: self.expiry,
        }
    }

    fn encode(&self) -> Vec<u8> {
        let header = self.header();
        let version = (self.era, self.revision);
        let part: UnsignedPart = match &self.content {
            Content::Records(list) => {
                let owned: Vec<(EntryNo, String, Vec<u8>, bool)> = list
                    .iter()
                    .map(|&(entry, live)| (entry, id(entry), body(entry, version), live))
                    .collect();
                let records: Vec<EntryRecord<'_>> = owned
                    .iter()
                    .map(|(entry, id, body, live)| match live {
                        true => EntryRecord::upsert(kind(*entry), id, body),
                        false => EntryRecord::tombstone(kind(*entry), id),
                    })
                    .collect();
                encode_records_part(&header, &records).expect("a valid part")
            }
            Content::Slice(entry, index) => {
                let bytes = record_bytes(*entry, version);
                let slice_count = SliceFraming::slice_count_for(bytes.len()).expect("it is sliced");
                let slice_index = (*index).min(slice_count - 1);
                let framing = SliceFraming {
                    entry_key: EntryKey::derive(0, kind(*entry), &id(*entry)),
                    slice_index,
                    slice_count,
                    entry_len: bytes.len() as u32,
                };
                let at = usize::from(slice_index) * MAX_SLICE_DATA;
                let end = bytes.len().min(at + MAX_SLICE_DATA);
                encode_slice_part(&header, &framing, &bytes[at..end]).expect("a valid part")
            }
            Content::Refresh => encode_refresh_part(&header).expect("a valid part"),
        };
        part.with_signature([0; PART_SIGNATURE_SIZE])
    }

    fn deliver(&self, rx: &mut CapPartReceiver, now: Now) -> PartVerdict {
        let bytes = self.encode();
        let part = Part::decode(&bytes).expect("a valid part");
        rx.receive(self.peer, self.origin, &part, now)
    }
}

#[derive(Clone, Debug)]
enum Step {
    Deliver(Message),
    /// The monotonic clock goes on, the wall clock goes on or back.
    Wait { mono_ms: u64, unix_ms: i64 },
    Tick,
    ForgetPeer(u64),
    ForgetOrigin(u64),
}

impl Value for Step {
    fn draw(source: &mut Source) -> Self {
        match source.up_to(15) {
            0..=10 => Self::Deliver(Message::draw(source)),
            11 | 12 => Self::Wait {
                mono_ms: source.pick(&[1, 400, 6_000]),
                unix_ms: source.pick(&[1, 1_000, 40_000, 120_000, -2_000]),
            },
            13 => Self::Tick,
            14 => Self::ForgetPeer(source.up_to(1)),
            _ => Self::ForgetOrigin(source.up_to(2)),
        }
    }
}

/// A receiver in a state that some trace leads to. It prints as the trace.
struct World {
    all_kinds: bool,
    trace: Vec<Step>,
    rx: CapPartReceiver,
    now: Now,
}

impl core::fmt::Debug for World {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "after (all kinds: {}) {:#?}", self.all_kinds, self.trace)
    }
}

impl Value for World {
    fn draw(source: &mut Source) -> Self {
        let all_kinds = source.up_to(3) != 1;
        Self::after(all_kinds, source.list(40, Step::draw))
    }
}

impl World {
    fn after(all_kinds: bool, trace: Vec<Step>) -> Self {
        let interest = match all_kinds {
            true => KindInterest::ALL,
            false => KindInterest::only(&[EntryKind(0), EntryKind(1)]),
        };
        let mut world = Self {
            all_kinds,
            rx: CapPartReceiver::new(PROFILE).with_interest(interest),
            now: START,
            trace: Vec::new(),
        };
        for step in &trace {
            world.step(step);
        }
        world.trace = trace;
        world
    }

    fn step(&mut self, step: &Step) {
        match step {
            Step::Deliver(message) => {
                message.deliver(&mut self.rx, self.now);
            }
            Step::Wait { mono_ms, unix_ms } => {
                self.now.mono_ms += mono_ms;
                self.now.unix_ms = self.now.unix_ms.saturating_add_signed(*unix_ms);
            }
            Step::Tick => self.rx.tick(self.now),
            Step::ForgetPeer(peer) => self.rx.forget_peer(*peer),
            Step::ForgetOrigin(origin) => self.rx.forget_origin(*origin),
        }
    }

    /// The era held of `message`'s stream, unless all of it has lapsed.
    fn standing_era(&self, message: &Message) -> Option<u64> {
        let state = self.rx.streams.get(&message.stream())?;
        (!state.lapsed(self.now)).then_some(state.era)
    }

    fn entries(&self, stream: StreamId) -> BTreeMap<EntryKey, Entry> {
        self.rx.entries(stream).map(|(key, entry)| (*key, entry.clone())).collect()
    }
}

// ────────────────────────────── the invariant ─────────────────────────────

/// What always holds between calls: the derived fields agree with what they
/// are derived from, and no budget of the profile is exceeded.
fn inv(rx: &CapPartReceiver) -> bool {
    let ranks: BTreeSet<(Rank, StreamId)> = rx.streams.iter().map(|(id, s)| (s.rank, *id)).collect();
    let incomplete: BTreeSet<StreamId> =
        rx.streams.iter().filter(|(_, s)| !s.complete).map(|(id, _)| *id).collect();
    let queued: usize = rx.by_peer.values().map(VecDeque::len).sum();
    rx.order == ranks
        && rx.incomplete == incomplete
        && rx.streams.len() <= rx.profile.max_streams
        && rx.streams.values().all(|state| stream_inv(rx, state))
        && queued == rx.partials.len()
        && rx.by_peer.values().all(|q| !q.is_empty() && q.len() <= rx.profile.max_partials_per_peer)
        && rx.partials.iter().all(|(id, partial)| partial_inv(rx, id, partial))
}

fn stream_inv(rx: &CapPartReceiver, state: &StreamState) -> bool {
    let profile = &rx.profile;
    let parts: usize = state.revisions.values().map(|b| usize::from(b.part_count)).sum();
    state.complete == state.compute_complete()
        && state.rank.0 != state.entries.is_empty()
        && state.rank.1 <= rx.touches
        && state.held_bytes == state.entries.values().map(|e| e.body.len()).sum::<usize>()
        && state.held_bytes <= profile.max_stream_bytes
        && state.tracked_parts == parts
        && parts <= profile.max_parts_per_stream
        && state.skipped.len() <= parts
        && state.revisions.keys().next_back() == Some(&state.highest_revision)
        && state.highest_revision < profile.max_revisions
        && state.entries.len() + state.tombstones.len() <= profile.max_entries_per_stream
        && state.refused.len() <= profile.max_entries_per_stream
        && state.revisions.values().all(bitmap_inv)
        && state.entries.iter().all(|(key, entry)| {
            (entry.era, entry.revision) <= (state.era, state.highest_revision)
                && !state.tombstones.contains_key(key)
                && !state.refused.contains_key(key)
        })
        && state.tombstones.values().all(|t| t.era == state.era)
}

fn bitmap_inv(bitmap: &Bitmap) -> bool {
    let held = (0..bitmap.part_count).filter(|&part| bitmap.get(part)).count();
    let set: u32 = bitmap.bits.iter().map(|word| word.count_ones()).sum();
    bitmap.have == set && held == set as usize
}

fn partial_inv(rx: &CapPartReceiver, id: &PartialId, partial: &Partial) -> bool {
    let held: Vec<u16> = partial.slices.iter().flatten().map(|(part, _)| *part).collect();
    let queued = rx.by_peer.get(&partial.owner).map_or(0, |q| q.iter().filter(|x| *x == id).count());
    let tracked = rx.streams.get(&id.stream).is_some_and(|state| {
        state.era == id.era
            && state
                .revisions
                .get(&id.revision)
                .is_some_and(|bitmap| held.iter().all(|&part| bitmap.get(part)))
    });
    queued == 1
        && tracked
        && partial.slices.len() == usize::from(partial.slice_count)
        && held.len() == usize::from(partial.received)
        && 0 < partial.received
        && partial.received < partial.slice_count
        && partial.entry_len as usize <= rx.profile.max_entry_bytes
}

/// No trace makes the receiver panic. The other laws start where a trace ends,
/// and could not show the trace if one did.
#[law]
fn no_trace_panics(all_kinds: bool, trace: Vec<Step>) -> bool {
    World::after(all_kinds, trace);
    true
}

#[law]
fn a_new_receiver_keeps_the_invariant(all: bool) -> bool {
    let interest = if all { KindInterest::ALL } else { KindInterest::only(&[]) };
    inv(&CapPartReceiver::new(PROFILE).with_interest(interest))
}

#[law(when(inv(&world.rx)))]
fn receive_keeps_the_invariant(mut world: World, message: Message) -> bool {
    message.deliver(&mut world.rx, world.now);
    inv(&world.rx)
}

#[law(when(inv(&world.rx)))]
fn tick_keeps_the_invariant(mut world: World) -> bool {
    world.rx.tick(world.now);
    inv(&world.rx)
}

#[law(when(inv(&world.rx)))]
fn forgetting_keeps_the_invariant(mut world: World, peer: bool, who: u8) -> bool {
    let who = u64::from(who % 3);
    world.step(&if peer { Step::ForgetPeer(who) } else { Step::ForgetOrigin(who) });
    inv(&world.rx)
}

// ───────────────────────────────── fencing ────────────────────────────────

/// Until everything held of a stream has lapsed, a part of an older era is not
/// taken in and changes no entry.
#[law(when(world.standing_era(&message).is_some_and(|era| message.era < era)))]
fn an_older_era_is_fenced(mut world: World, message: Message) -> bool {
    let before = world.entries(message.stream());
    let verdict = message.deliver(&mut world.rx, world.now);
    verdict != PartVerdict::Accepted && world.entries(message.stream()) == before
}

/// Within a standing era, nothing brings back an older version of an entry than
/// the one held, removed or refused.
#[law(when(world.standing_era(&message).is_some_and(|era| message.era >= era)))]
fn a_version_never_goes_back(mut world: World, message: Message) -> bool {
    let state = &world.rx.streams[&message.stream()];
    let mut known: Vec<(EntryKey, (u64, u32))> =
        state.entries.iter().map(|(key, e)| (*key, (e.era, e.revision))).collect();
    for (key, t) in state.tombstones.iter().chain(&state.refused) {
        known.push((*key, (t.era, t.revision)));
    }
    message.deliver(&mut world.rx, world.now);
    let after = world.entries(message.stream());
    known.iter().all(|(key, version)| {
        after.get(key).is_none_or(|entry| (entry.era, entry.revision) >= *version)
    })
}

// ───────────────────────────── entries and time ───────────────────────────

/// Whatever arrives in whatever order, an entry that is held is one the origin
/// announced, whole and of a single version.
#[law]
fn only_whole_entries_are_held(world: World) -> bool {
    world.rx.streams.values().flat_map(|state| state.entries.values()).all(|entry| {
        (0..=6).any(|no| {
            entry.id == id(no)
                && entry.kind == kind(no)
                && entry.body == body(no, (entry.era, entry.revision))
        })
    })
}

/// A part that was taken in is a duplicate when it comes again.
#[law(when(!matches!(message.content, Content::Refresh)))]
fn taking_a_part_in_twice_changes_nothing(mut world: World, message: Message) -> bool {
    if message.deliver(&mut world.rx, world.now) != PartVerdict::Accepted {
        return true;
    }
    let before = world.entries(message.stream());
    message.deliver(&mut world.rx, world.now) == PartVerdict::Duplicate
        && world.entries(message.stream()) == before
}

/// A tick removes the entries that have expired and no others, unless it falls
/// in the second that the last sweep was for.
///
/// The exception is real: when the wall clock steps back, a part arrives, and
/// the clock returns to the second already swept, an entry that has expired
/// stays until the next second. See `docs/net-laws.md`.
#[law(when(world.rx.swept_secs != Some(world.now.unix_secs())))]
fn a_tick_removes_what_has_expired(mut world: World) -> bool {
    let secs = world.now.unix_secs();
    let streams: Vec<StreamId> = world.rx.streams().collect();
    let live = |entries: BTreeMap<EntryKey, Entry>| -> BTreeMap<EntryKey, Entry> {
        entries.into_iter().filter(|(_, e)| u64::from(e.expiry) > secs).collect()
    };
    let before: Vec<_> = streams.iter().map(|s| live(world.entries(*s))).collect();
    world.rx.tick(world.now);
    let after: Vec<_> = streams.iter().map(|s| world.entries(*s)).collect();
    before == after
}

/// What is buffered of unfinished entries is bounded by the profile.
#[law]
fn unfinished_entries_are_bounded(world: World) -> bool {
    let per_peer = PROFILE.max_partials_per_peer * PROFILE.max_entry_bytes;
    world.rx.partial_bytes() <= world.rx.by_peer.len() * per_peer
}

// ───────────────────────────────── repair ─────────────────────────────────

/// Together the `Want`s name exactly the missing parts, in order, and each is
/// within the bounds of the wire format.
#[law]
fn wants_name_what_is_missing(gaps: Vec<(u8, u8)>, short: bool) -> bool {
    let mut ranges = Vec::new();
    let mut next = 0u16;
    for (skip, len) in gaps {
        let first = next + u16::from(skip);
        // Short ones reach the limit on ranges, long ones that on parts.
        let last = first + u16::from(if short { len % 3 } else { len });
        ranges.push(PartRange::new(first, last));
        next = last + 2;
    }
    let missing = MissingRevision {
        era: 1,
        revision: 0,
        ranges: ranges.clone(),
        count_known: true,
        last_arrival_ms: None,
        flowing_ms: 0,
        arrivals: 0,
        highest_arrived: None,
    };
    let parts = |ranges: &[PartRange]| -> Vec<u16> {
        ranges.iter().flat_map(|r| r.first..=r.last).collect()
    };
    let wants = revision_wants(StreamId { origin: 1, scope: 0 }, &missing);
    let named: Vec<u16> = wants.iter().flat_map(|want| parts(&want.ranges)).collect();
    named == parts(&ranges)
        && wants.iter().all(|want| {
            (1..=MAX_WANT_RANGES).contains(&want.ranges.len())
                && parts(&want.ranges).len() <= MAX_WANT_PARTS
        })
}

// ────────────────────────────────── codec ─────────────────────────────────

/// Damage to a part never makes the decoder panic, and what it still accepts
/// encodes back to the same bytes, the signature aside.
#[law]
fn what_decodes_encodes_back(message: Message, edits: Vec<(u16, u8)>, cut: u8) -> bool {
    let mut bytes = message.encode();
    for (at, value) in edits {
        let at = usize::from(at) % bytes.len();
        bytes[at] = value;
    }
    bytes.truncate(bytes.len() - usize::from(cut % 4));
    let Ok(part) = Part::decode(&bytes) else {
        return true;
    };
    let again = match &part.payload {
        PartPayload::Records(records) => encode_records_part(&part.header, records),
        PartPayload::Slice { framing, data } => encode_slice_part(&part.header, framing, data),
        PartPayload::Refresh => encode_refresh_part(&part.header),
    };
    again.is_ok_and(|unsigned| unsigned.with_signature(part.signature()) == bytes)
}
