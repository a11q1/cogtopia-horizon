//! The grave payload: a validated snapshot of a player's inventory and XP.
//!
//! NBT schema, version 1:
//!
//! | Field | NBT type | Meaning |
//! | --- | --- | --- |
//! | `version` | `Int` | schema version, exactly `1` |
//! | `owner_uuid` | `String` | canonical UUID of the dead player |
//! | `owner_name` | `String` | the player's name at death, 64 chars max |
//! | `items` | `List<Compound>` | 0 to 41 `{slot:Int 0..40, item:Compound}` entries |
//! | `xp` | `Int` | total experience points, `0..=i32::MAX` |
//! | `created_at` | `Long` | game time of the death, `0..` |
//! | `expires_at` | `Long` | game time to expire at; `0` means never |
//! | `protected` | `Byte` | `1` disables expiry whatever `expires_at` says |
//! | `name` | `String` | grave label, 128 chars max |
//!
//! `items` is sparse: the slot number is explicit, so a grave never writes 41
//! empty compounds. The 41 slots are vanilla's player inventory: 0 to 35 main,
//! 36 feet, 37 legs, 38 chest, 39 head and 40 the off hand. Each `item` is the
//! SDK's `ItemStack` NBT escape (`id`, `count`, optional `components`), so a
//! damaged or enchanted stack keeps its component patch. The grave itself does
//! not resolve item ids: the shape is validated without a host (the tick and
//! the client tag need that), and `resolve_items` asks the host at restore time.
use mod_api::{Compound, Host, Identifier, ItemStack, Tag};

/// NBT schema version written by this build.
pub const SCHEMA_VERSION: i32 = 1;
/// Vanilla's player inventory slots: 36 main, 4 armour and the off hand.
pub const SLOT_COUNT: usize = 41;
/// Vanilla's container upper bound, also the largest count a grave holds.
pub const MAX_ITEM_COUNT: u32 = 99;
/// Longest accepted `owner_name`, in Unicode scalar values.
pub const MAX_OWNER_CHARS: usize = 64;
/// Longest accepted `name`, in Unicode scalar values.
pub const MAX_NAME_CHARS: usize = 128;
/// The all-zero UUID marks a grave placed without a death record (the marker).
pub const ZERO_UUID: &str = "00000000-0000-0000-0000-000000000000";
/// A guard against an NBT level loop on absurd input; the vanilla curve stays
/// far below it for any legal `xp` (`i32::MAX` reaches about level 15,000).
const MAX_XP_LEVEL: i32 = 100_000;

/// One saved slot. `item` is a validated `ItemStack::to_nbt` compound.
#[derive(Clone, Debug, PartialEq)]
pub struct GraveItem {
    pub slot: u32,
    pub item: Compound,
}

/// One grave, decoded from its saved NBT.
#[derive(Clone, Debug, PartialEq)]
pub struct Grave {
    pub owner_uuid: String,
    pub owner_name: String,
    pub items: Vec<GraveItem>,
    pub xp: i32,
    pub created_at: i64,
    pub expires_at: i64,
    pub protected: bool,
    pub name: String,
}

impl Grave {
    /// A grave placed without a death record: no owner, no items, no XP, and
    /// protected so an orphan block never disappears on its own.
    pub fn marker() -> Self {
        Self {
            owner_uuid: ZERO_UUID.to_owned(),
            owner_name: String::new(),
            items: Vec::new(),
            xp: 0,
            created_at: 0,
            expires_at: 0,
            protected: true,
            name: String::new(),
        }
    }

    /// A death grave. `items` is expected sorted by slot; `snapshot` sorts it.
    pub fn new(
        owner_uuid: String,
        owner_name: String,
        items: Vec<GraveItem>,
        xp: i32,
        created_at: i64,
        name: String,
    ) -> Self {
        Self {
            owner_uuid,
            owner_name,
            items,
            xp,
            created_at,
            expires_at: 0,
            protected: false,
            name,
        }
    }

    /// Encode the documented schema. `decode` accepts everything this writes.
    pub fn encode(&self) -> Compound {
        let items = self
            .items
            .iter()
            .map(|item| {
                Tag::compound([
                    ("slot", Tag::Int(item.slot as i32)),
                    ("item", Tag::Compound(item.item.clone())),
                ])
            })
            .collect();
        let mut nbt = Compound::new();
        nbt.insert("version".into(), Tag::Int(SCHEMA_VERSION));
        nbt.insert(
            "owner_uuid".into(),
            Tag::String(self.owner_uuid.as_str().into()),
        );
        nbt.insert(
            "owner_name".into(),
            Tag::String(self.owner_name.as_str().into()),
        );
        nbt.insert("items".into(), Tag::List(items));
        nbt.insert("xp".into(), Tag::Int(self.xp));
        nbt.insert("created_at".into(), Tag::Long(self.created_at));
        nbt.insert("expires_at".into(), Tag::Long(self.expires_at));
        nbt.insert("protected".into(), Tag::Byte(i8::from(self.protected)));
        nbt.insert("name".into(), Tag::String(self.name.as_str().into()));
        nbt
    }

    /// Decode and validate the shape. This never touches the host registry, so
    /// a grave whose mod item is missing still decodes; `resolve_items` is the
    /// host-aware step a restore must pass.
    pub fn decode(nbt: &Compound) -> Result<Self, String> {
        let version = read_int(nbt, "version")?;
        if version != SCHEMA_VERSION {
            return Err(format!(
                "unsupported version {version}; this build writes {SCHEMA_VERSION}"
            ));
        }

        let owner_uuid = read_string(nbt, "owner_uuid")?;
        if !is_canonical_uuid(&owner_uuid) {
            return Err(format!("owner_uuid {owner_uuid:?} is not a canonical UUID"));
        }
        let owner_name = read_string(nbt, "owner_name")?;
        if owner_name.chars().count() > MAX_OWNER_CHARS {
            return Err(format!(
                "owner_name is longer than {MAX_OWNER_CHARS} characters"
            ));
        }

        let items = match field(nbt, "items") {
            Some(Tag::List(entries)) => decode_items(entries)?,
            Some(_) => return Err("items must be a list".to_owned()),
            None => return Err("missing items".to_owned()),
        };

        let xp = read_int(nbt, "xp")?;
        if xp < 0 {
            return Err(format!("xp must be 0 or more, got {xp}"));
        }
        let created_at = read_long(nbt, "created_at")?;
        if created_at < 0 {
            return Err(format!("created_at must be 0 or more, got {created_at}"));
        }
        let expires_at = read_long(nbt, "expires_at")?;
        if expires_at < 0 {
            return Err(format!("expires_at must be 0 or more, got {expires_at}"));
        }
        if expires_at > 0 && created_at > 0 && expires_at < created_at {
            return Err(format!(
                "expires_at {expires_at} is before created_at {created_at}"
            ));
        }

        let protected = match field(nbt, "protected") {
            Some(Tag::Byte(value)) => match value {
                0 => false,
                1 => true,
                other => return Err(format!("protected must be 0 or 1, got {other}")),
            },
            Some(_) => return Err("protected must be a byte".to_owned()),
            None => return Err("missing protected".to_owned()),
        };

        let name = read_string(nbt, "name")?;
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(format!("name is longer than {MAX_NAME_CHARS} characters"));
        }

        Ok(Self {
            owner_uuid,
            owner_name,
            items,
            xp,
            created_at,
            expires_at,
            protected,
            name,
        })
    }

    /// Resolve every saved item through the live registry. An unknown item id,
    /// a zero or oversized count or a malformed component patch refuses the
    /// whole list, so a restore never hands over a partial inventory.
    pub fn resolve_items(&self, host: &dyn Host) -> Result<Vec<ItemStack>, String> {
        let mut stacks = Vec::with_capacity(self.items.len());
        for (index, saved) in self.items.iter().enumerate() {
            let stack = ItemStack::from_nbt(host, &saved.item).ok_or_else(|| {
                format!(
                    "items[{index}] (slot {}) does not resolve to a live item stack",
                    saved.slot
                )
            })?;
            if !(1..=MAX_ITEM_COUNT).contains(&stack.count()) {
                return Err(format!(
                    "items[{index}] (slot {}) has count {}; the limit is 1..={MAX_ITEM_COUNT}",
                    saved.slot,
                    stack.count()
                ));
            }
            stacks.push(stack);
        }
        Ok(stacks)
    }

    /// Whether there is anything to restore.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.xp == 0
    }

    /// The TTL rule. A protected grave never expires, whatever `expires_at`
    /// holds; `expires_at == 0` means no deadline.
    pub fn is_expired(&self, now: i64) -> bool {
        !self.protected && self.expires_at > 0 && now >= self.expires_at
    }

    /// Set the TTL. Zero ticks means "never expire" and turns protection on;
    /// a positive TTL clears protection and stores `now + ticks`.
    pub fn set_ttl(&mut self, now: i64, ticks: i64) {
        if ticks <= 0 {
            self.expires_at = 0;
            self.protected = true;
        } else {
            self.expires_at = now.saturating_add(ticks);
            self.protected = false;
        }
    }

    /// What the client update tag carries: owner, name and TTL, but no items and
    /// no XP. A grave's contents are private to the server; nothing renders
    /// them in P0, and the chunk update tag reaches every tracking player.
    pub fn public_view(&self) -> Self {
        Self {
            items: Vec::new(),
            xp: 0,
            ..self.clone()
        }
    }

    /// The grave after a successful restore: nothing left to give, protected so
    /// a leftover block cannot expire before an admin removes it.
    pub fn consumed(&self) -> Self {
        Self {
            items: Vec::new(),
            xp: 0,
            expires_at: 0,
            protected: true,
            ..self.clone()
        }
    }

    /// One readable line for `/gravestone info`.
    pub fn summary(&self, pos: [i32; 3]) -> String {
        let owner = if self.owner_uuid == ZERO_UUID {
            "unowned".to_owned()
        } else {
            let name = if self.owner_name.is_empty() {
                "?"
            } else {
                &self.owner_name
            };
            format!("{name} ({})", self.owner_uuid)
        };
        let slots = if self.items.is_empty() {
            "empty".to_owned()
        } else {
            self.items
                .iter()
                .map(|saved| format!("{}:{}", saved.slot, item_label(&saved.item)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (level, points) = split_xp(self.xp);
        let needed = xp_needed(level);
        format!(
            "grave at {}: owner={owner} items={}/{} xp={} (level {}, {}/{}) created_at={} expires_at={} protected={} name={:?} slots=[{slots}]",
            format_pos(pos),
            self.items.len(),
            SLOT_COUNT,
            self.xp,
            level,
            points,
            needed,
            self.created_at,
            if self.expires_at == 0 {
                "never".to_owned()
            } else {
                self.expires_at.to_string()
            },
            self.protected,
            self.name,
        )
    }
}

/// Decode the `items` list: at most 41 entries, unique slots in `0..=40`,
/// non-empty item compounds with a namespaced id and a `1..=99` count.
fn decode_items(entries: &[Tag]) -> Result<Vec<GraveItem>, String> {
    if entries.len() > SLOT_COUNT {
        return Err(format!(
            "items holds {} entries; the player inventory has {SLOT_COUNT} slots",
            entries.len()
        ));
    }
    let mut items = Vec::with_capacity(entries.len());
    let mut seen = [false; SLOT_COUNT];
    for (index, entry) in entries.iter().enumerate() {
        let Tag::Compound(entry) = entry else {
            return Err(format!("items[{index}] must be a compound"));
        };
        let slot = read_int(entry, "slot")?;
        if !(0..SLOT_COUNT as i32).contains(&slot) {
            return Err(format!(
                "items[{index}].slot must be between 0 and {}, got {slot}",
                SLOT_COUNT - 1
            ));
        }
        let slot = slot as usize;
        if seen[slot] {
            return Err(format!("items lists slot {slot} twice"));
        }
        seen[slot] = true;
        let item = match field(entry, "item") {
            Some(Tag::Compound(item)) if !item.is_empty() => item.clone(),
            Some(_) => return Err(format!("items[{index}].item must be a non-empty compound")),
            None => return Err(format!("items[{index}] is missing item")),
        };
        validate_item(&item, index)?;
        items.push(GraveItem {
            slot: slot as u32,
            item,
        });
    }
    Ok(items)
}

/// Validate one saved `ItemStack` escape without a host.
fn validate_item(item: &Compound, index: usize) -> Result<(), String> {
    match field(item, "id") {
        Some(Tag::String(value)) => {
            let id = value
                .to_string()
                .map_err(|_| format!("items[{index}].item.id is not valid UTF-16"))?;
            if Identifier::parse_namespaced(&id).is_none() {
                return Err(format!(
                    "items[{index}].item.id {id:?} is not a namespaced item id"
                ));
            }
        }
        Some(_) => return Err(format!("items[{index}].item.id must be a string")),
        None => return Err(format!("items[{index}].item is missing id")),
    }
    match field(item, "count") {
        None => {}
        Some(Tag::Int(value)) if (1..=MAX_ITEM_COUNT as i32).contains(value) => {}
        Some(Tag::Long(value)) if (1..=MAX_ITEM_COUNT as i64).contains(value) => {}
        Some(_) => {
            return Err(format!(
                "items[{index}].item.count must be between 1 and {MAX_ITEM_COUNT}"
            ));
        }
    }
    if let Some(value) = field(item, "components")
        && !matches!(value, Tag::Compound(_))
    {
        return Err(format!("items[{index}].item.components must be a compound"));
    }
    Ok(())
}

/// The vanilla XP curve: points needed to go from `level` to `level + 1`.
pub fn xp_needed(level: i32) -> i32 {
    if level >= 31 {
        9 * level - 158
    } else if level >= 16 {
        5 * level - 38
    } else {
        2 * level + 7
    }
}

/// Split a total experience point count into the level it buys and the points
/// left in that level's bar, as the game shows them.
pub fn split_xp(mut total: i32) -> (i32, i32) {
    if total <= 0 {
        return (0, 0);
    }
    let mut level = 0;
    while level < MAX_XP_LEVEL {
        let needed = xp_needed(level);
        if needed <= 0 {
            break;
        }
        if total < needed {
            return (level, total);
        }
        total -= needed;
        level += 1;
    }
    (level, total)
}

/// A canonical lowercase UUID from its 128-bit value.
pub fn format_uuid(uuid: u128) -> String {
    let hex = format!("{uuid:032x}");
    match (
        hex.get(0..8),
        hex.get(8..12),
        hex.get(12..16),
        hex.get(16..20),
        hex.get(20..32),
    ) {
        (Some(a), Some(b), Some(c), Some(d), Some(e)) => {
            format!("{a}-{b}-{c}-{d}-{e}")
        }
        // A 32-character lowercase hex string always splits; the fallback is
        // unreachable and keeps the function panic-free.
        _ => hex,
    }
}

/// Whether `text` is a canonical UUID (8-4-4-4-12 hex groups). Uppercase hex
/// is accepted on read; the writer only emits lowercase.
pub fn is_canonical_uuid(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

/// `id xcount` for the summary; never panics on a malformed entry.
fn item_label(item: &Compound) -> String {
    let id = match field(item, "id") {
        Some(Tag::String(value)) => value.to_string().unwrap_or_else(|_| "?".to_owned()),
        _ => "?".to_owned(),
    };
    let count = match field(item, "count") {
        Some(Tag::Int(value)) => *value,
        Some(Tag::Long(value)) => i32::try_from(*value).unwrap_or(0),
        _ => 1,
    };
    format!("{id} x{count}")
}

pub(crate) fn format_pos([x, y, z]: [i32; 3]) -> String {
    format!("{x} {y} {z}")
}

/// Read a compound entry without allocating a UTF-16 key per lookup.
pub(crate) fn field<'a>(nbt: &'a Compound, key: &str) -> Option<&'a Tag> {
    nbt.iter()
        .find(|(name, _)| name.0.iter().copied().eq(key.encode_utf16()))
        .map(|(_, value)| value)
}

pub(crate) fn read_int(nbt: &Compound, key: &str) -> Result<i32, String> {
    match field(nbt, key) {
        Some(Tag::Int(value)) => Ok(*value),
        Some(_) => Err(format!("{key} must be an int")),
        None => Err(format!("missing {key}")),
    }
}

fn read_long(nbt: &Compound, key: &str) -> Result<i64, String> {
    match field(nbt, key) {
        Some(Tag::Long(value)) => Ok(*value),
        Some(_) => Err(format!("{key} must be a long")),
        None => Err(format!("missing {key}")),
    }
}

pub(crate) fn read_string(nbt: &Compound, key: &str) -> Result<String, String> {
    match field(nbt, key) {
        Some(Tag::String(value)) => value
            .to_string()
            .map_err(|_| format!("{key} is not valid UTF-16")),
        Some(_) => Err(format!("{key} must be a string")),
        None => Err(format!("missing {key}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;

    fn item(slot: u32, id: &str, count: u32) -> GraveItem {
        let host = test_support::host();
        let stack = test_support::stack(&host, id, count);
        GraveItem {
            slot,
            item: stack.to_nbt(&host).expect("fixture stack encodes"),
        }
    }

    fn sample() -> Grave {
        Grave {
            owner_uuid: format_uuid(0x1234_5678_9abc_def0_1122_3344_5566_7788),
            owner_name: "Steve".to_owned(),
            items: vec![
                item(0, "minecraft:stone", 64),
                item(40, "minecraft:stick", 3),
            ],
            xp: 1000,
            created_at: 1200,
            expires_at: 2400,
            protected: false,
            name: "Steve's grave".to_owned(),
        }
    }

    #[test]
    fn nbt_round_trip_keeps_every_field() {
        let grave = sample();
        assert_eq!(Grave::decode(&grave.encode()), Ok(grave));
    }

    #[test]
    fn the_marker_is_owned_by_nobody_and_never_expires() {
        let marker = Grave::marker();
        let decoded = Grave::decode(&marker.encode()).expect("marker decodes");
        assert_eq!(decoded, marker);
        assert!(decoded.protected);
        assert!(!decoded.is_expired(i64::MAX));
        assert!(marker.summary([0, 64, 0]).contains("owner=unowned"));
    }

    #[test]
    fn items_are_capped_at_the_forty_one_player_slots() {
        let mut grave = Grave::marker();
        grave.items = (0..SLOT_COUNT as u32)
            .map(|slot| GraveItem {
                slot,
                item: item(0, "minecraft:stone", 1).item,
            })
            .collect();
        assert_eq!(Grave::decode(&grave.encode()), Ok(grave.clone()));

        grave.items.push(GraveItem {
            slot: 0,
            item: item(0, "minecraft:stone", 1).item,
        });
        assert!(Grave::decode(&grave.encode()).is_err());
    }

    #[test]
    fn duplicate_and_out_of_range_slots_are_refused() {
        let mut nbt = Grave::marker().encode();
        nbt.insert(
            "items".into(),
            Tag::List(vec![
                Tag::compound([
                    ("slot", Tag::Int(0)),
                    ("item", Tag::Compound(item(0, "minecraft:stone", 1).item)),
                ]),
                Tag::compound([
                    ("slot", Tag::Int(0)),
                    ("item", Tag::Compound(item(0, "minecraft:stone", 1).item)),
                ]),
            ]),
        );
        assert!(Grave::decode(&nbt).is_err());

        let mut out_of_range = Grave::marker().encode();
        out_of_range.insert(
            "items".into(),
            Tag::List(vec![Tag::compound([
                ("slot", Tag::Int(SLOT_COUNT as i32)),
                ("item", Tag::Compound(item(0, "minecraft:stone", 1).item)),
            ])]),
        );
        assert!(Grave::decode(&out_of_range).is_err());
    }

    #[test]
    fn malformed_items_are_refused() {
        let good = item(0, "minecraft:stone", 1).item;

        let mut missing_id = good.clone();
        missing_id.remove(&"id".into());
        assert!(validate_item(&missing_id, 0).is_err());

        let mut bad_id = good.clone();
        bad_id.insert("id".into(), Tag::String("stone".into()));
        assert!(validate_item(&bad_id, 0).is_err());

        let mut zero_count = good.clone();
        zero_count.insert("count".into(), Tag::Int(0));
        assert!(validate_item(&zero_count, 0).is_err());

        let mut huge_count = good.clone();
        huge_count.insert("count".into(), Tag::Int(MAX_ITEM_COUNT as i32 + 1));
        assert!(validate_item(&huge_count, 0).is_err());

        let mut bad_components = good;
        bad_components.insert("components".into(), Tag::Int(1));
        assert!(validate_item(&bad_components, 0).is_err());
    }

    #[test]
    fn malformed_headers_are_refused() {
        let mut future = Grave::marker().encode();
        future.insert("version".into(), Tag::Int(SCHEMA_VERSION + 1));
        assert!(Grave::decode(&future).is_err());

        let mut bad_uuid = Grave::marker().encode();
        bad_uuid.insert("owner_uuid".into(), Tag::String("Steve".into()));
        assert!(Grave::decode(&bad_uuid).is_err());

        let mut negative_xp = Grave::marker().encode();
        negative_xp.insert("xp".into(), Tag::Int(-1));
        assert!(Grave::decode(&negative_xp).is_err());

        let mut early_expiry = Grave::new(
            ZERO_UUID.to_owned(),
            String::new(),
            Vec::new(),
            0,
            100,
            String::new(),
        )
        .encode();
        early_expiry.insert("expires_at".into(), Tag::Long(50));
        assert!(Grave::decode(&early_expiry).is_err());

        let mut bad_protected = Grave::marker().encode();
        bad_protected.insert("protected".into(), Tag::Byte(2));
        assert!(Grave::decode(&bad_protected).is_err());

        let mut long_name = Grave::marker().encode();
        long_name.insert(
            "name".into(),
            Tag::String("x".repeat(MAX_NAME_CHARS + 1).as_str().into()),
        );
        assert!(Grave::decode(&long_name).is_err());
    }

    #[test]
    fn xp_splits_into_the_vanilla_level_curve() {
        assert_eq!(split_xp(0), (0, 0));
        assert_eq!(split_xp(-5), (0, 0));
        assert_eq!(split_xp(7), (1, 0));
        assert_eq!(split_xp(16), (2, 0));
        assert_eq!(split_xp(91), (7, 0));
        assert_eq!(split_xp(100), (7, 9));
        assert_eq!(split_xp(1000), (26, 3));
        assert_eq!(xp_needed(0), 7);
        assert_eq!(xp_needed(15), 37);
        assert_eq!(xp_needed(16), 42);
        assert_eq!(xp_needed(30), 112);
        assert_eq!(xp_needed(31), 121);
    }

    #[test]
    fn ttl_and_protection_decide_expiry() {
        let mut grave = sample();
        grave.set_ttl(500, 100);
        assert_eq!(grave.expires_at, 600);
        assert!(!grave.protected);
        assert!(!grave.is_expired(599));
        assert!(grave.is_expired(600));
        assert!(grave.is_expired(601));

        grave.set_ttl(700, 0);
        assert_eq!(grave.expires_at, 0);
        assert!(grave.protected);
        assert!(!grave.is_expired(i64::MAX));
    }

    #[test]
    fn consumed_keeps_the_identity_but_nothing_to_restore() {
        let grave = sample();
        let consumed = grave.consumed();
        assert!(consumed.is_empty());
        assert!(consumed.protected);
        assert_eq!(consumed.owner_uuid, grave.owner_uuid);
        assert_eq!(consumed.created_at, grave.created_at);
    }

    #[test]
    fn snapshot_items_resolve_back_to_the_same_stacks() {
        let host = test_support::host();
        let mut sword = test_support::stack(&host, "minecraft:diamond_sword", 1);
        sword.set_damage(5);
        let stone = test_support::stack(&host, "minecraft:stone", 64);
        let grave = Grave::new(
            ZERO_UUID.to_owned(),
            "Steve".to_owned(),
            vec![
                GraveItem {
                    slot: 0,
                    item: stone.to_nbt(&host).expect("stone encodes"),
                },
                GraveItem {
                    slot: 40,
                    item: sword.to_nbt(&host).expect("sword encodes"),
                },
            ],
            0,
            0,
            String::new(),
        );

        let resolved = grave.resolve_items(&host).expect("items resolve");
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].count(), 64);
        assert_eq!(resolved[1].count(), 1);
        assert_eq!(resolved[1].damage(), 5);
        assert!(resolved[0].same_item(&stone));
        assert!(resolved[1].same_item(&sword));
    }

    #[test]
    fn resolve_refuses_an_unknown_item_id() {
        let host = test_support::host();
        let mut item = item(0, "minecraft:stone", 1).item;
        item.insert("id".into(), Tag::String("minecraft:not_an_item".into()));
        let grave = Grave::new(
            ZERO_UUID.to_owned(),
            String::new(),
            vec![GraveItem { slot: 0, item }],
            0,
            0,
            String::new(),
        );
        assert!(grave.resolve_items(&host).is_err());
    }

    #[test]
    fn summary_names_the_owner_slots_and_xp() {
        let line = sample().summary([10, 63, 5]);
        assert!(line.contains("grave at 10 63 5"));
        assert!(line.contains("owner=Steve (12345678-9abc-def0-1122-334455667788)"));
        assert!(line.contains("items=2/41"));
        assert!(line.contains("0:minecraft:stone x64"));
        assert!(line.contains("40:minecraft:stick x3"));
        assert!(line.contains("xp=1000 (level 26, 3/92)"));
    }
}
