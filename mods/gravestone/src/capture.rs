//! The death path: snapshot a player, place the grave, then clear the player.
//!
//! The order is deliberate. The snapshot is taken and written into a placed
//! grave **before** any inventory slot is cleared. If any step of the capture
//! fails, the inventory is left untouched. The clear itself runs in an SDK
//! transaction, so a refusal on slot 30 puts slots 0 to 29 back and the grave
//! is removed.
use mod_api::{
    BlockUpdateFlags, Host, HostTransaction, ItemStack, LevelRef, PlayerRef, ServerHost,
};

use crate::grave::{Grave, GraveItem, MAX_ITEM_COUNT, MAX_OWNER_CHARS, SLOT_COUNT, format_uuid};
use crate::{GRAVE_ID, floor_coord, is_grave};

/// How far above the death position the capture scans for a replaceable block.
pub const MAX_SCAN_UP: i32 = 8;

/// One captured player state. `slots` is exactly the set the clear must empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub items: Vec<GraveItem>,
    pub slots: Vec<u32>,
    pub xp: i32,
}

/// What a death produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureReport {
    /// The player died with nothing to save, so no grave was placed.
    Empty,
    /// A grave was placed and the inventory (and XP when possible) cleared.
    Grave {
        pos: [i32; 3],
        items: usize,
        xp: i32,
        xp_cleared: bool,
    },
}

/// Build the snapshot from an already-read inventory and experience value.
/// The list is sorted by slot so two equal snapshots encode identically. Every
/// slot is validated and every stack is encoded before anything is placed.
pub fn snapshot_from_parts(
    host: &dyn Host,
    mut slots: Vec<(u32, ItemStack)>,
    xp: i32,
) -> Result<Snapshot, String> {
    if slots.len() > SLOT_COUNT {
        return Err(format!(
            "the inventory has {} occupied slots; a grave holds {SLOT_COUNT}",
            slots.len()
        ));
    }
    slots.sort_by_key(|(slot, _)| *slot);
    let mut items = Vec::with_capacity(slots.len());
    let mut cleared = Vec::with_capacity(slots.len());
    let mut previous = None;
    for (slot, stack) in slots {
        if slot >= SLOT_COUNT as u32 {
            return Err(format!(
                "inventory slot {slot} is outside 0..={}",
                SLOT_COUNT - 1
            ));
        }
        if previous == Some(slot) {
            return Err(format!("inventory lists slot {slot} twice"));
        }
        previous = Some(slot);
        let count = stack.count();
        if !(1..=MAX_ITEM_COUNT).contains(&count) {
            return Err(format!(
                "the stack in slot {slot} has count {count}; the limit is 1..={MAX_ITEM_COUNT}"
            ));
        }
        let item = stack.to_nbt(host).ok_or_else(|| {
            format!("cannot encode the stack in slot {slot}: the host cannot name its item")
        })?;
        items.push(GraveItem { slot, item });
        cleared.push(slot);
    }
    Ok(Snapshot {
        items,
        slots: cleared,
        xp: xp.max(0),
    })
}

/// Read the live player and snapshot it. Both reads are optional in the SDK;
/// a missing one refuses the capture rather than guessing.
pub fn player_snapshot(host: &dyn Host, player: PlayerRef) -> Result<Snapshot, String> {
    let slots = player
        .inventory_slots(host)
        .ok_or_else(|| "the server did not expose the player's inventory".to_owned())?;
    let xp = player
        .experience(host)
        .ok_or_else(|| "the server did not expose the player's experience".to_owned())?;
    snapshot_from_parts(host, slots, xp.total)
}

/// Scan from the feet upward for the first block `replaceable` accepts. The
/// closure isolates the world read so this rule is testable without a level.
pub fn choose_grave_pos(
    feet: [i32; 3],
    mut replaceable: impl FnMut([i32; 3]) -> Option<bool>,
) -> Option<[i32; 3]> {
    for dy in 0..=MAX_SCAN_UP {
        let y = feet[1].checked_add(dy)?;
        let pos = [feet[0], y, feet[2]];
        if replaceable(pos) == Some(true) {
            return Some(pos);
        }
    }
    None
}

/// The live-world wrapper around `choose_grave_pos`.
pub fn grave_position(host: &dyn Host, level: LevelRef, feet: [i32; 3]) -> Option<[i32; 3]> {
    use mod_api::HostBlockStates;
    choose_grave_pos(feet, |pos| {
        let state = level.block_state(host, pos)?;
        host.block_states().replaceable(state)
    })
}

/// Place `gravestone:grave` and write `grave` into its block entity. Any
/// failure removes the block again, so a failed capture leaves no empty grave.
pub fn place_grave(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    grave: &Grave,
) -> Result<(), String> {
    let state = host
        .block_state_id(GRAVE_ID)
        .ok_or_else(|| format!("the block {GRAVE_ID} is not registered"))?;
    match level.set_block(
        host,
        pos,
        state,
        BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS,
    ) {
        Ok(true) => {}
        Ok(false) => return Err("the level refused to place the grave block".to_owned()),
        Err(error) => return Err(format!("cannot place the grave block: {error:?}")),
    }

    let Some(entity) = host.block_entity(level, pos) else {
        let _ = level.remove_block(host, pos, false);
        return Err("the placed block has no block entity".to_owned());
    };
    if !is_grave(host, entity) {
        let _ = level.remove_block(host, pos, false);
        return Err("the placed block entity is not a gravestone grave".to_owned());
    }
    match entity.replace_data(host, grave.encode()) {
        Ok(true) => Ok(()),
        Ok(false) => {
            let _ = level.remove_block(host, pos, false);
            Err("the grave block entity refused its death record".to_owned())
        }
        Err(error) => {
            let _ = level.remove_block(host, pos, false);
            Err(format!("cannot write the grave block entity: {error:?}"))
        }
    }
}

/// Empty the captured slots. Called inside a transaction by the death path.
fn clear_inventory(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    slots: &[u32],
) -> Result<(), String> {
    for slot in slots {
        player
            .set_inventory_slot(host, *slot, None)
            .map_err(|error| format!("cannot clear inventory slot {slot}: {error:?}"))?;
    }
    Ok(())
}

/// Reset the visible experience bar. The SDK has no setter for
/// `totalExperience`, so only the level and the bar are cleared; the hidden
/// total is a documented P0 gap.
fn clear_xp(host: &mut dyn ServerHost, player: PlayerRef) -> Result<(), String> {
    if !player.set_experience_levels(host, 0) {
        return Err("the player refused the experience level write".to_owned());
    }
    if !player.set_experience_points(host, 0) {
        return Err("the player refused the experience progress write".to_owned());
    }
    Ok(())
}

/// Capture a death: read the player, place a grave, clear the inventory in a
/// transaction and then reset the experience bar. Nothing is cleared before
/// the grave's payload is on disk.
pub fn capture_on_death(
    host: &mut dyn ServerHost,
    player: PlayerRef,
) -> Result<CaptureReport, String> {
    let level = player
        .level(host)
        .ok_or_else(|| "the player's level is unavailable".to_owned())?;
    let entity = player.entity();
    let [x, y, z] = entity
        .position(host)
        .ok_or_else(|| "the player's position is unavailable".to_owned())?;
    let feet = [
        floor_coord(x, "x")?,
        floor_coord(y, "y")?,
        floor_coord(z, "z")?,
    ];

    let snapshot = player_snapshot(host, player)?;
    if snapshot.items.is_empty() && snapshot.xp == 0 {
        return Ok(CaptureReport::Empty);
    }

    let pos = grave_position(host, level, feet).ok_or_else(|| {
        "no replaceable block within eight blocks above the death position".to_owned()
    })?;
    let now = level.game_time(host).unwrap_or(0);
    let owner_name = player
        .name(host)
        .unwrap_or_default()
        .chars()
        .take(MAX_OWNER_CHARS)
        .collect::<String>();
    let name = if owner_name.is_empty() {
        String::new()
    } else {
        format!("{owner_name}'s grave")
    };
    let item_count = snapshot.items.len();
    let xp = snapshot.xp;
    let grave = Grave::new(
        format_uuid(player.uuid()),
        owner_name,
        snapshot.items,
        xp,
        now,
        name,
    );
    place_grave(host, level, pos, &grave)?;

    if let Err(error) = host.transaction(|host, _tx| -> Result<(), String> {
        clear_inventory(host, player, &snapshot.slots)
    }) {
        // Nothing was cleared: the transaction rolled the slots back. Remove
        // the grave so the same items cannot exist in two places.
        if !level.remove_block(host, pos, false) {
            empty_leftover(host, level, pos);
        }
        return Err(format!(
            "{error}; the grave was removed and the inventory was kept"
        ));
    }

    let xp_cleared = match clear_xp(host, player) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("gravestone: captured items but not experience: {error}");
            // Do not keep the same XP in two places. When the bar is visibly
            // not empty, drop the grave's copy so a later restore cannot add
            // it again; the hidden `totalExperience` has no setter either way.
            let visible_cleared = player
                .experience(host)
                .is_some_and(|xp| xp.level == 0 && xp.progress == 0.0);
            if !visible_cleared {
                drop_grave_xp(host, level, pos);
            }
            false
        }
    };

    Ok(CaptureReport::Grave {
        pos,
        items: item_count,
        xp,
        xp_cleared,
    })
}

/// Remove the XP from a grave whose player kept a non-empty experience bar.
fn drop_grave_xp(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    if let Some(entity) = host.block_entity(level, pos)
        && is_grave(host, entity)
        && let Some(nbt) = entity.data(host)
        && let Ok(mut grave) = Grave::decode(&nbt)
    {
        grave.xp = 0;
        let _ = entity.replace_data(host, grave.encode());
    }
}

/// If removing a failed grave block fails too, overwrite its payload so a later
/// restore cannot duplicate the inventory that stayed with the player.
fn empty_leftover(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    if let Some(entity) = host.block_entity(level, pos)
        && is_grave(host, entity)
    {
        let _ = entity.replace_data(host, Grave::marker().encode());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support;

    #[test]
    fn snapshot_captures_every_slot_and_sorts_it() {
        let host = test_support::host();
        let slots = vec![
            (40, test_support::stack(&host, "minecraft:stick", 3)),
            (0, test_support::stack(&host, "minecraft:stone", 64)),
        ];
        let snapshot = snapshot_from_parts(&host, slots, 100).expect("snapshot");
        assert_eq!(snapshot.slots, vec![0, 40]);
        assert_eq!(snapshot.items.len(), 2);
        assert_eq!(snapshot.items[0].slot, 0);
        assert_eq!(snapshot.items[1].slot, 40);
        assert_eq!(snapshot.xp, 100);
    }

    #[test]
    fn snapshot_refuses_duplicate_out_of_range_and_oversized_slots() {
        let host = test_support::host();
        let stone = || test_support::stack(&host, "minecraft:stone", 1);

        assert!(snapshot_from_parts(&host, vec![(0, stone()), (0, stone())], 0).is_err());
        assert!(snapshot_from_parts(&host, vec![(SLOT_COUNT as u32, stone())], 0).is_err());
        let oversized = test_support::stack(&host, "minecraft:stone", MAX_ITEM_COUNT + 1);
        assert!(snapshot_from_parts(&host, vec![(0, oversized)], 0).is_err());
    }

    #[test]
    fn an_empty_death_produces_no_grave_record() {
        let host = test_support::host();
        let snapshot = snapshot_from_parts(&host, Vec::new(), 0).expect("empty");
        assert!(snapshot.items.is_empty());
        assert!(snapshot.slots.is_empty());
        assert_eq!(snapshot.xp, 0);
    }

    #[test]
    fn a_negative_total_is_captured_as_zero() {
        let host = test_support::host();
        let snapshot = snapshot_from_parts(&host, Vec::new(), -50).expect("snapshot");
        assert_eq!(snapshot.xp, 0);
    }

    #[test]
    fn the_grave_position_is_the_first_replaceable_block_above_the_feet() {
        let mut visited = Vec::new();
        let chosen = choose_grave_pos([4, 64, -9], |pos| {
            visited.push(pos[1]);
            (pos[1] >= 66).then_some(true)
        });
        assert_eq!(chosen, Some([4, 66, -9]));
        assert_eq!(visited, vec![64, 65, 66]);

        assert_eq!(
            choose_grave_pos([4, 64, -9], |_| Some(false)),
            None,
            "a solid column has no grave position"
        );
        assert_eq!(
            choose_grave_pos([4, 64, -9], |_| None),
            None,
            "an unreadable block is not replaceable"
        );
    }

    #[test]
    fn the_scan_is_bounded_to_eight_blocks_above_the_feet() {
        let mut last = 0;
        let chosen = choose_grave_pos([0, 0, 0], |pos| {
            last = pos[1];
            Some(false)
        });
        assert_eq!(chosen, None);
        assert_eq!(last, MAX_SCAN_UP);
    }
}
