//! The drawer payload: a validated four-slot item inventory.
//!
//! NBT schema, version 1:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, exactly `1` |
//! | `items` | `List<Compound>` | 0 to 4 slots; an empty compound is an empty slot |
//! | `capacity` | `Int` | per-slot item limit, `1..=99` |
//! | `locked` | `Byte` | `1` accepts only items the drawer already holds |
//! | `void` | `Byte` | `1` destroys what does not fit instead of leaving it |
//! | `name` | `String` | drawer name, 128 characters max |
//!
//! The item stacks themselves use the SDK's `ItemStack` codec: `ItemStack::from_nbt`
//! resolves the canonical item id through the host registry and rejects unknown
//! ids, zero counts and malformed component patches. The drawer adds its own
//! per-slot checks (capacity and the item's own stack limit) on top.
use mod_api::{Compound, Host, Identifier, ItemStack, Tag};

/// Number of item slots in one drawer.
pub const SLOT_COUNT: usize = 4;
/// Default per-slot item limit written by the first tick.
pub const DEFAULT_CAPACITY: u32 = 32;
/// Smallest accepted per-slot limit.
pub const MIN_CAPACITY: u32 = 1;
/// Largest accepted per-slot limit. Vanilla's own container upper bound is 99.
pub const MAX_CAPACITY: u32 = 99;
/// Longest accepted `name`, in Unicode scalar values.
pub const MAX_NAME_CHARS: usize = 128;
/// NBT schema version written by this build.
pub const SCHEMA_VERSION: i32 = 1;

/// What one insert did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InsertReport {
    /// Items that entered the drawer.
    pub inserted: u32,
    /// Items the `void` flag destroyed because they did not fit.
    pub voided: u32,
    /// Items that did not enter and were not destroyed.
    pub left: u32,
    /// The insert was refused entirely because the drawer is locked to other items.
    pub locked: bool,
}

impl InsertReport {
    /// Whether the drawer accepted or destroyed nothing at all.
    pub fn moved_nothing(&self) -> bool {
        self.inserted == 0 && self.voided == 0
    }
}

/// One drawer: its settings and its four slots.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawer {
    /// Per-slot item limit, independent of the item's own maximum stack size.
    pub capacity: u32,
    /// Refuse items the drawer does not already hold.
    pub locked: bool,
    /// Destroy overflow instead of leaving it in the caller's hand.
    pub void: bool,
    /// Stored name, never rendered in P0.
    pub name: String,
    /// The four slots, empty when `None`.
    pub slots: [Option<ItemStack>; SLOT_COUNT],
}

impl Drawer {
    /// A fresh drawer: 32 per slot, unlocked, no void, no name and four empty slots.
    pub fn marker() -> Self {
        Self {
            capacity: DEFAULT_CAPACITY,
            locked: false,
            void: false,
            name: String::new(),
            slots: std::array::from_fn(|_| None),
        }
    }

    /// Encode the canonical schema. Every value is validated first, so a compound
    /// this returns can be decoded again.
    pub fn encode(&self, host: &dyn Host) -> Result<Compound, String> {
        self.validate(host)?;
        let mut items = Vec::with_capacity(SLOT_COUNT);
        for (index, slot) in self.slots.iter().enumerate() {
            let entry = match slot {
                None => Compound::new(),
                Some(stack) => stack.to_nbt(host).ok_or_else(|| {
                    format!(
                        "cannot encode items[{index}]: the host cannot name item {:?}",
                        stack.item()
                    )
                })?,
            };
            items.push(Tag::Compound(entry));
        }
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert("items".into(), Tag::List(items));
        nbt.insert("capacity".into(), Tag::Int(self.capacity as i32));
        nbt.insert("locked".into(), Tag::Byte(i8::from(self.locked)));
        nbt.insert("void".into(), Tag::Byte(i8::from(self.void)));
        nbt.insert("name".into(), Tag::String(self.name.as_str().into()));
        Ok(nbt)
    }

    /// Decode and fully validate a saved payload. Unknown item ids, zero or
    /// oversized counts, malformed stacks and a bad schema are all refused.
    pub fn decode(host: &dyn Host, nbt: &Compound) -> Result<Self, String> {
        let version = read_int(nbt, "version")?;
        if version != SCHEMA_VERSION {
            return Err(format!(
                "unsupported version {version}; this build writes {SCHEMA_VERSION}"
            ));
        }
        let capacity = read_capacity(nbt)?;
        let locked = read_flag(nbt, "locked")?;
        let void = read_flag(nbt, "void")?;
        let name = read_name(nbt)?;

        let mut slots: [Option<ItemStack>; SLOT_COUNT] = std::array::from_fn(|_| None);
        for (index, entry) in read_items(nbt)?.iter().enumerate() {
            let Tag::Compound(entry) = entry else {
                return Err(format!("items[{index}] must be a compound"));
            };
            if entry.is_empty() {
                continue;
            }
            let target = slots.get_mut(index).ok_or_else(|| {
                format!("items[{index}] is outside the drawer's {SLOT_COUNT} slots")
            })?;
            *target = Some(decode_stack(host, entry, index, capacity)?);
        }

        let drawer = Self {
            capacity,
            locked,
            void,
            name,
            slots,
        };
        drawer.validate(host)?;
        Ok(drawer)
    }

    /// The same checks as [`Self::decode`], without resolving item ids.
    ///
    /// `block_entity_update_tag` gets no host, so it can only validate the shape
    /// (types, bounds, item-id syntax); registry identity stays the tick/command
    /// decode's job. This function is therefore not sufficient to accept a
    /// payload for gameplay.
    pub fn validate_shape(nbt: &Compound) -> Result<(), String> {
        let version = read_int(nbt, "version")?;
        if version != SCHEMA_VERSION {
            return Err(format!(
                "unsupported version {version}; this build writes {SCHEMA_VERSION}"
            ));
        }
        let capacity = read_capacity(nbt)?;
        let _ = read_flag(nbt, "locked")?;
        let _ = read_flag(nbt, "void")?;
        let _ = read_name(nbt)?;
        for (index, entry) in read_items(nbt)?.iter().enumerate() {
            let Tag::Compound(entry) = entry else {
                return Err(format!("items[{index}] must be a compound"));
            };
            if entry.is_empty() {
                continue;
            }
            let id = read_stack_id(entry, index)?;
            Identifier::parse(&id)
                .map_err(|_| format!("items[{index}].id {id:?} is not a valid identifier"))?;
            let count = read_stack_count(entry, index)?;
            if count > capacity {
                return Err(format!(
                    "items[{index}] holds {count} items; the slot capacity is {capacity}"
                ));
            }
        }
        Ok(())
    }

    /// Shared value checks, used by `encode` and after `decode`.
    fn validate(&self, host: &dyn Host) -> Result<(), String> {
        if !(MIN_CAPACITY..=MAX_CAPACITY).contains(&self.capacity) {
            return Err(format!(
                "capacity must be between {MIN_CAPACITY} and {MAX_CAPACITY}, got {}",
                self.capacity
            ));
        }
        if self.name.chars().count() > MAX_NAME_CHARS {
            return Err(format!("name is longer than {MAX_NAME_CHARS} characters"));
        }
        for (index, slot) in self.slots.iter().enumerate() {
            let Some(stack) = slot else {
                continue;
            };
            if stack.count() > self.capacity {
                return Err(format!(
                    "items[{index}] holds {} items; the slot capacity is {}",
                    stack.count(),
                    self.capacity
                ));
            }
            let limit = limit_for(host, self.capacity, stack);
            if stack.count() > limit {
                return Err(format!(
                    "items[{index}] holds {} items; the item's limit in this drawer is {limit}",
                    stack.count()
                ));
            }
        }
        Ok(())
    }

    /// Insert `count` items of `stack`, merging into matching stacks first and
    /// then filling empty slots, up to `capacity` and the item's own limit.
    ///
    /// A locked drawer only accepts items it already holds, including into empty
    /// slots; an empty locked drawer therefore refuses every insert. With `void`,
    /// whatever still does not fit is destroyed and reported as `voided`.
    pub fn insert(&mut self, host: &dyn Host, stack: &ItemStack, count: u32) -> InsertReport {
        if count == 0 {
            return InsertReport::default();
        }
        let limit = limit_for(host, self.capacity, stack);
        let holds_item = self
            .slots
            .iter()
            .flatten()
            .any(|held| held.is_stackable_with(stack));
        if self.locked && !holds_item {
            return InsertReport {
                left: count,
                locked: true,
                ..InsertReport::default()
            };
        }

        let mut remaining = count;
        let mut inserted = 0;

        // Merge into existing stacks of the same item and components.
        for slot in &mut self.slots {
            if remaining == 0 {
                break;
            }
            let Some(held) = slot else {
                continue;
            };
            if !held.is_stackable_with(stack) {
                continue;
            }
            let room = limit.saturating_sub(held.count());
            let moved = room.min(remaining);
            if moved == 0 || held.grow(moved).is_err() {
                continue;
            }
            inserted += moved;
            remaining -= moved;
        }

        // Fill empty slots with this item. A locked drawer reaches here only when
        // it already held the item, so the lock still gates the item kind.
        for slot in &mut self.slots {
            if remaining == 0 {
                break;
            }
            if slot.is_some() {
                continue;
            }
            let moved = limit.min(remaining);
            let mut part = stack.clone();
            if part.set_count(moved).is_err() {
                continue;
            }
            *slot = Some(part);
            inserted += moved;
            remaining -= moved;
        }

        let voided = if remaining > 0 && self.void {
            let destroyed = remaining;
            remaining = 0;
            destroyed
        } else {
            0
        };

        InsertReport {
            inserted,
            voided,
            left: remaining,
            locked: false,
        }
    }

    /// Take up to `count` items out of `slot`. An empty slot, an out-of-range
    /// slot and a zero count are refused; the remaining stack stays in place.
    pub fn extract(&mut self, slot: usize, count: u32) -> Result<ItemStack, String> {
        let held = self
            .slots
            .get_mut(slot)
            .ok_or_else(|| format!("slot {slot} is outside 0..{SLOT_COUNT}"))?;
        let stack = held
            .as_ref()
            .ok_or_else(|| format!("slot {slot} is empty"))?;
        let taken = count.min(stack.count());
        if taken == 0 {
            return Err("count must be at least 1".to_owned());
        }
        let split = stack.clone().split(taken);
        let out = split.taken.ok_or_else(|| format!("slot {slot} is empty"))?;
        *held = split.remainder;
        Ok(out)
    }

    /// Every item held, across all four slots.
    pub fn total_items(&self) -> u64 {
        self.slots
            .iter()
            .flatten()
            .map(|stack| u64::from(stack.count()))
            .sum()
    }

    /// The `/drawers info` report: settings, every slot and the total.
    pub fn describe(&self, host: &dyn Host, pos: [i32; 3]) -> String {
        let mut lines = vec![format!(
            "drawers at {}: {} slots, capacity {}/slot, locked={}, void={}, name={:?}, total {} item(s)",
            format_pos(pos),
            SLOT_COUNT,
            self.capacity,
            self.locked,
            self.void,
            self.name,
            self.total_items()
        )];
        for (index, slot) in self.slots.iter().enumerate() {
            match slot {
                Some(stack) => lines.push(format!(
                    "  slot {index}: {} x {} ({}/{})",
                    stack.count(),
                    stack.item().id(host),
                    stack.count(),
                    self.capacity
                )),
                None => lines.push(format!("  slot {index}: empty (0/{})", self.capacity)),
            }
        }
        lines.join("\n")
    }
}

/// The effective per-slot limit for one stack: the drawer capacity, capped by
/// the item's own maximum stack size and by a `minecraft:max_stack_size`
/// component on the stack. A missing or zero limit falls back to the capacity
/// (and never below 1).
fn limit_for(host: &dyn Host, capacity: u32, stack: &ItemStack) -> u32 {
    let from_component = stack
        .components()
        .and_then(|components| field(components.as_nbt(), "minecraft:max_stack_size"))
        .and_then(unsigned_value);
    let from_item = host.max_stack_size(stack.item());
    let limit = from_component.or(from_item).unwrap_or(capacity).max(1);
    capacity.min(limit)
}

fn decode_stack(
    host: &dyn Host,
    entry: &Compound,
    index: usize,
    capacity: u32,
) -> Result<ItemStack, String> {
    let id = read_stack_id(entry, index)?;
    let identifier = Identifier::parse(&id)
        .map_err(|_| format!("items[{index}].id {id:?} is not a valid identifier"))?;
    if host.item_key(&identifier).is_none() {
        return Err(format!("items[{index}].id {id:?} is not a known item"));
    }
    let stack = ItemStack::from_nbt(host, entry)
        .ok_or_else(|| format!("items[{index}] is not a valid item stack"))?;
    if stack.count() > capacity {
        return Err(format!(
            "items[{index}] holds {} items; the slot capacity is {capacity}",
            stack.count()
        ));
    }
    Ok(stack)
}

fn read_capacity(nbt: &Compound) -> Result<u32, String> {
    let value = read_int(nbt, "capacity")?;
    if !(MIN_CAPACITY as i32..=MAX_CAPACITY as i32).contains(&value) {
        return Err(format!(
            "capacity must be between {MIN_CAPACITY} and {MAX_CAPACITY}, got {value}"
        ));
    }
    Ok(value as u32)
}

fn read_int(nbt: &Compound, key: &str) -> Result<i32, String> {
    match field(nbt, key) {
        Some(Tag::Int(value)) => Ok(*value),
        Some(_) => Err(format!("{key} must be an int")),
        None => Err(format!("missing {key}")),
    }
}

fn read_flag(nbt: &Compound, key: &str) -> Result<bool, String> {
    match field(nbt, key) {
        Some(Tag::Byte(value)) => match value {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(format!("{key} must be 0 or 1, got {other}")),
        },
        Some(_) => Err(format!("{key} must be a byte")),
        None => Err(format!("missing {key}")),
    }
}

fn read_name(nbt: &Compound) -> Result<String, String> {
    let name = match field(nbt, "name") {
        Some(Tag::String(value)) => value
            .to_string()
            .map_err(|_| "name is not valid UTF-16".to_owned())?,
        Some(_) => return Err("name must be a string".to_owned()),
        None => return Err("missing name".to_owned()),
    };
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("name is longer than {MAX_NAME_CHARS} characters"));
    }
    Ok(name)
}

fn read_items(nbt: &Compound) -> Result<&[Tag], String> {
    match field(nbt, "items") {
        Some(Tag::List(entries)) => {
            if entries.len() > SLOT_COUNT {
                return Err(format!(
                    "items holds {} entries; the drawer has {SLOT_COUNT} slots",
                    entries.len()
                ));
            }
            Ok(entries)
        }
        Some(_) => Err("items must be a list".to_owned()),
        None => Err("missing items".to_owned()),
    }
}

fn read_stack_id(entry: &Compound, index: usize) -> Result<String, String> {
    match field(entry, "id") {
        Some(Tag::String(value)) => value
            .to_string()
            .map_err(|_| format!("items[{index}].id is not valid UTF-16")),
        Some(_) => Err(format!("items[{index}].id must be a string")),
        None => Err(format!("items[{index}] is missing id")),
    }
}

fn read_stack_count(entry: &Compound, index: usize) -> Result<u32, String> {
    let count = field(entry, "count")
        .and_then(unsigned_value)
        .ok_or_else(|| format!("items[{index}].count must be a positive integer"))?;
    if count == 0 {
        return Err(format!("items[{index}].count must be at least 1"));
    }
    Ok(count)
}

fn unsigned_value(tag: &Tag) -> Option<u32> {
    match tag {
        Tag::Byte(value) => u32::try_from(*value).ok(),
        Tag::Short(value) => u32::try_from(*value).ok(),
        Tag::Int(value) => u32::try_from(*value).ok(),
        Tag::Long(value) => u32::try_from(*value).ok(),
        _ => None,
    }
}

/// Read a compound entry without allocating a UTF-16 key per lookup.
fn field<'a>(nbt: &'a Compound, key: &str) -> Option<&'a Tag> {
    nbt.iter()
        .find(|(name, _)| name.0.iter().copied().eq(key.encode_utf16()))
        .map(|(_, value)| value)
}

/// The block coordinates in the command feedback format.
pub fn format_pos([x, y, z]: [i32; 3]) -> String {
    format!("{x} {y} {z}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;

    fn drawer_with(host: &mod_api::testing::FakeHost, id: &str, count: u32) -> (Drawer, ItemStack) {
        let stack = test_support::stack(host, id, 1);
        let mut drawer = Drawer::marker();
        let report = drawer.insert(host, &stack, count);
        assert_eq!(report.inserted, count);
        (drawer, stack)
    }

    #[test]
    fn nbt_round_trip_keeps_every_field() {
        let host = test_support::host();
        let mut drawer = Drawer::marker();
        drawer.locked = true;
        drawer.void = true;
        drawer.name = "ores".to_owned();
        drawer.slots[0] = Some(test_support::stack(&host, "minecraft:stone", 12));
        drawer.slots[2] = Some(test_support::stack(&host, "minecraft:stick", 3));

        let nbt = drawer.encode(&host).expect("encode");
        let decoded = Drawer::decode(&host, &nbt).expect("decode");
        assert_eq!(decoded, drawer);
    }

    #[test]
    fn insert_fills_matching_stacks_then_empty_slots_up_to_capacity() {
        let host = test_support::host();
        let stone = test_support::stack(&host, "minecraft:stone", 1);
        let mut drawer = Drawer::marker();

        let report = drawer.insert(&host, &stone, 100);
        assert_eq!(report.inserted, 100);
        assert_eq!(report.left, 0);
        assert_eq!(
            drawer
                .slots
                .each_ref()
                .map(|slot| slot.as_ref().map_or(0, ItemStack::count)),
            [32, 32, 32, 4]
        );

        let report = drawer.insert(&host, &stone, 100);
        assert_eq!(report.inserted, 28);
        assert_eq!(report.left, 72);
        assert_eq!(drawer.total_items(), 128);

        // A second kind still has room in no slot.
        let stick = test_support::stack(&host, "minecraft:stick", 1);
        let report = drawer.insert(&host, &stick, 1);
        assert_eq!(report.inserted, 0);
        assert_eq!(report.left, 1);
        assert!(!report.locked);
    }

    #[test]
    fn void_destroys_overflow_instead_of_leaving_it() {
        let host = test_support::host();
        let stone = test_support::stack(&host, "minecraft:stone", 1);
        let mut drawer = Drawer::marker();
        assert_eq!(drawer.insert(&host, &stone, 128).inserted, 128);

        let report = drawer.insert(&host, &stone, 10);
        assert_eq!(report.inserted, 0);
        assert_eq!(report.left, 10);
        assert_eq!(report.voided, 0);
        assert!(report.moved_nothing());

        drawer.void = true;
        let report = drawer.insert(&host, &stone, 10);
        assert_eq!(report.inserted, 0);
        assert_eq!(report.left, 0);
        assert_eq!(report.voided, 10);
        assert!(!report.moved_nothing());
        assert_eq!(drawer.total_items(), 128);
    }

    #[test]
    fn lock_refuses_an_item_the_drawer_does_not_hold() {
        let host = test_support::host();
        let (mut drawer, stone) = drawer_with(&host, "minecraft:stone", 5);
        drawer.locked = true;

        let stick = test_support::stack(&host, "minecraft:stick", 1);
        let report = drawer.insert(&host, &stick, 3);
        assert_eq!(report.inserted, 0);
        assert_eq!(report.left, 3);
        assert!(report.locked);
        assert!(drawer.slots[1].is_none());

        let report = drawer.insert(&host, &stone, 5);
        assert_eq!(report.inserted, 5);
        assert_eq!(report.left, 0);
        assert!(!report.locked);
        assert_eq!(drawer.slots[0].as_ref().map(ItemStack::count), Some(10));
    }

    #[test]
    fn lock_still_fills_empty_slots_with_the_item_it_holds() {
        let host = test_support::host();
        let (mut drawer, stone) = drawer_with(&host, "minecraft:stone", 32);
        assert_eq!(drawer.slots[0].as_ref().map(ItemStack::count), Some(32));
        drawer.locked = true;

        let report = drawer.insert(&host, &stone, 5);
        assert_eq!(report.inserted, 5);
        assert_eq!(report.left, 0);
        assert_eq!(drawer.slots[1].as_ref().map(ItemStack::count), Some(5));
    }

    #[test]
    fn invalid_oversized_and_unknown_items_are_refused() {
        let mut host = test_support::host();
        let nbt = Drawer::marker().encode(&host).expect("marker");

        let with_slot = |entry: Compound| {
            let mut nbt = nbt.clone();
            nbt.insert(
                "items".into(),
                Tag::List(vec![
                    Tag::Compound(entry),
                    Tag::Compound(Compound::new()),
                    Tag::Compound(Compound::new()),
                    Tag::Compound(Compound::new()),
                ]),
            );
            nbt
        };
        let stack_entry = |id: &str, count: i32| {
            let mut entry = Compound::new();
            entry.insert("id".into(), Tag::String(id.into()));
            entry.insert("count".into(), Tag::Int(count));
            entry
        };

        let unknown = with_slot(stack_entry("minecraft:not_a_real_item", 1));
        let error = Drawer::decode(&host, &unknown).expect_err("unknown item");
        assert!(error.contains("not a known item"), "{error}");

        for count in [0, -1, DEFAULT_CAPACITY as i32 + 1] {
            let bad = with_slot(stack_entry("minecraft:stone", count));
            assert!(
                Drawer::decode(&host, &bad).is_err(),
                "count {count} should be refused"
            );
        }

        let mut five = nbt.clone();
        five.insert(
            "items".into(),
            Tag::List(vec![Tag::Compound(Compound::new()); 5]),
        );
        assert!(Drawer::decode(&host, &five).is_err());

        let mut wrong_entry = nbt.clone();
        wrong_entry.insert("items".into(), Tag::List(vec![Tag::Int(1)]));
        assert!(Drawer::decode(&host, &wrong_entry).is_err());

        let mut future = nbt.clone();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(Drawer::decode(&host, &future).is_err());

        let mut bad_flag = nbt.clone();
        bad_flag.insert("locked".into(), Tag::Byte(2));
        assert!(Drawer::decode(&host, &bad_flag).is_err());

        // The item's own limit is tighter than the drawer capacity.
        host.registries
            .item_component("minecraft:stone", "minecraft:max_stack_size", Tag::Int(16));
        let too_many = with_slot(stack_entry("minecraft:stone", 20));
        let error = Drawer::decode(&host, &too_many).expect_err("item limit");
        assert!(error.contains("limit in this drawer"), "{error}");
    }

    #[test]
    fn extract_takes_at_most_what_the_slot_holds() {
        let host = test_support::host();
        let (mut drawer, _) = drawer_with(&host, "minecraft:stone", 10);

        let taken = drawer.extract(0, 4).expect("extract 4");
        assert_eq!(taken.count(), 4);
        assert_eq!(drawer.slots[0].as_ref().map(ItemStack::count), Some(6));

        let taken = drawer.extract(0, 100).expect("extract rest");
        assert_eq!(taken.count(), 6);
        assert!(drawer.slots[0].is_none());

        assert!(drawer.extract(0, 1).is_err());
        assert!(drawer.extract(SLOT_COUNT, 1).is_err());
    }

    #[test]
    fn shape_validation_accepts_canonical_nbt_and_refuses_a_bad_version() {
        let host = test_support::host();
        let nbt = Drawer::marker().encode(&host).expect("marker");
        assert!(Drawer::validate_shape(&nbt).is_ok());

        let mut future = nbt.clone();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(Drawer::validate_shape(&future).is_err());

        let mut oversized = nbt;
        let mut entry = Compound::new();
        entry.insert("id".into(), Tag::String("minecraft:stone".into()));
        entry.insert("count".into(), Tag::Int(DEFAULT_CAPACITY as i32 + 1));
        oversized.insert("items".into(), Tag::List(vec![Tag::Compound(entry)]));
        assert!(Drawer::validate_shape(&oversized).is_err());
    }
}
